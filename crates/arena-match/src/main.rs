//! LoL-style matchmaking + thin fight relay for Astral Clash.
//! Queues `1v1` (2) and `2v2` (4), then relays host state / guest inputs.

use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::sync::Arc;

use arena_net::{ClientMsg, PeerInfo, QueueMode, ServerMsg};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::Router;
use futures_util::{SinkExt, StreamExt};
use tokio::sync::{mpsc, RwLock};
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;
use uuid::Uuid;

type Tx = mpsc::UnboundedSender<String>;

#[derive(Clone)]
struct App {
    inner: Arc<RwLock<World>>,
}

struct World {
    clients: HashMap<Uuid, Client>,
    queue_1v1: VecDeque<Uuid>,
    queue_2v2: VecDeque<Uuid>,
    rooms: HashMap<String, Room>,
}

struct Client {
    id: Uuid,
    name: String,
    pick: u8,
    stage: u8,
    stocks: u8,
    tx: Tx,
    room: Option<String>,
    slot: Option<u8>,
}

struct Room {
    id: String,
    mode: QueueMode,
    host: Uuid,
    members: Vec<Uuid>, // index = slot
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "arena_match=info,tower_http=info".into()),
        )
        .init();

    let app = App {
        inner: Arc::new(RwLock::new(World {
            clients: HashMap::new(),
            queue_1v1: VecDeque::new(),
            queue_2v2: VecDeque::new(),
            rooms: HashMap::new(),
        })),
    };

    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(3001);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    tracing::info!("arena-match listening on {addr}");

    let router = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/ws", get(ws_handler))
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(app);

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, router).await?;
    Ok(())
}

async fn ws_handler(ws: WebSocketUpgrade, State(app): State<App>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| client_session(app, socket))
}

async fn client_session(app: App, socket: WebSocket) {
    let id = Uuid::new_v4();
    let (mut sink, mut stream) = socket.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();

    {
        let mut w = app.inner.write().await;
        w.clients.insert(
            id,
            Client {
                id,
                name: format!("Pilot-{}", &id.to_string()[..8]),
                pick: 0,
                stage: 0,
                stocks: 3,
                tx: tx.clone(),
                room: None,
                slot: None,
            },
        );
    }
    let _ = tx.send(arena_net::encode_json(&ServerMsg::Welcome {
        id: id.to_string(),
    }));

    let writer = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if sink.send(Message::Text(msg.into())).await.is_err() {
                break;
            }
        }
    });

    while let Some(Ok(msg)) = stream.next().await {
        let text = match msg {
            Message::Text(t) => t.to_string(),
            Message::Binary(b) => String::from_utf8_lossy(&b).into_owned(),
            Message::Close(_) => break,
            Message::Ping(_) | Message::Pong(_) => continue,
        };
        let Some(parsed) = arena_net::decode_client(&text) else {
            continue;
        };
        if let Err(e) = handle_msg(&app, id, parsed).await {
            tracing::warn!("client {id}: {e:#}");
            send(
                &app,
                id,
                &ServerMsg::Error {
                    message: e.to_string(),
                },
            )
            .await;
        }
    }

    cleanup(&app, id).await;
    writer.abort();
}

async fn send(app: &App, id: Uuid, msg: &ServerMsg) {
    let json = arena_net::encode_json(msg);
    let w = app.inner.read().await;
    if let Some(c) = w.clients.get(&id) {
        debug_assert_eq!(c.id, id);
        let _ = c.tx.send(json);
    }
}

async fn handle_msg(app: &App, id: Uuid, msg: ClientMsg) -> anyhow::Result<()> {
    match msg {
        ClientMsg::Queue {
            mode,
            name,
            pick,
            stage,
            stocks,
        } => {
            {
                let mut w = app.inner.write().await;
                leave_queues(&mut w, id);
                if let Some(c) = w.clients.get_mut(&id) {
                    if !name.trim().is_empty() {
                        c.name = name.chars().take(18).collect();
                    }
                    c.pick = pick.min(3);
                    c.stage = stage.min(3);
                    c.stocks = match stocks {
                        1 | 3 | 5 => stocks,
                        _ => 3,
                    };
                    if c.room.is_some() {
                        anyhow::bail!("already in a match");
                    }
                }
                match mode {
                    QueueMode::Ones => w.queue_1v1.push_back(id),
                    QueueMode::Twos => w.queue_2v2.push_back(id),
                }
            }
            try_match(app, mode).await;
            let (waiting, need) = {
                let w = app.inner.read().await;
                let q = match mode {
                    QueueMode::Ones => w.queue_1v1.len(),
                    QueueMode::Twos => w.queue_2v2.len(),
                };
                (q, mode.need())
            };
            send(
                app,
                id,
                &ServerMsg::Queued {
                    mode,
                    waiting,
                    need,
                },
            )
            .await;
            // Refresh queued counts for everyone still waiting in this mode.
            broadcast_queue_status(app, mode).await;
        }
        ClientMsg::Cancel => {
            depart(app, id, false).await;
        }
        ClientMsg::Input { frame, bits, mx } => {
            let (room_id, slot, members) = {
                let w = app.inner.read().await;
                let c = w.clients.get(&id).ok_or_else(|| anyhow::anyhow!("gone"))?;
                let room_id = c
                    .room
                    .clone()
                    .ok_or_else(|| anyhow::anyhow!("not in room"))?;
                let slot = c.slot.ok_or_else(|| anyhow::anyhow!("no slot"))?;
                let room = w
                    .rooms
                    .get(&room_id)
                    .ok_or_else(|| anyhow::anyhow!("room gone"))?;
                (room_id, slot, room.members.clone())
            };
            let payload = arena_net::encode_json(&ServerMsg::PeerInput {
                slot,
                frame,
                bits,
                mx,
            });
            let w = app.inner.read().await;
            for mid in members {
                if mid == id {
                    continue;
                }
                if let Some(c) = w.clients.get(&mid) {
                    if c.room.as_deref() == Some(room_id.as_str()) {
                        let _ = c.tx.send(payload.clone());
                    }
                }
            }
        }
        ClientMsg::State {
            frame,
            fighters,
            clock,
            shots,
            stage,
            stocks,
        } => {
            let (room_id, members, is_host) = {
                let w = app.inner.read().await;
                let c = w.clients.get(&id).ok_or_else(|| anyhow::anyhow!("gone"))?;
                let room_id = c
                    .room
                    .clone()
                    .ok_or_else(|| anyhow::anyhow!("not in room"))?;
                let room = w
                    .rooms
                    .get(&room_id)
                    .ok_or_else(|| anyhow::anyhow!("room gone"))?;
                (room_id, room.members.clone(), room.host == id)
            };
            if !is_host {
                anyhow::bail!("only host sends state");
            }
            let payload = arena_net::encode_json(&ServerMsg::PeerState {
                frame,
                fighters,
                clock,
                shots,
                stage,
                stocks,
            });
            let w = app.inner.read().await;
            for mid in members {
                if mid == id {
                    continue;
                }
                if let Some(c) = w.clients.get(&mid) {
                    if c.room.as_deref() == Some(room_id.as_str()) {
                        let _ = c.tx.send(payload.clone());
                    }
                }
            }
        }
        ClientMsg::Ping { ts } => {
            send(app, id, &ServerMsg::Pong { ts }).await;
        }
    }
    Ok(())
}

fn leave_queues(w: &mut World, id: Uuid) {
    w.queue_1v1.retain(|x| *x != id);
    w.queue_2v2.retain(|x| *x != id);
}

async fn broadcast_queue_status(app: &App, mode: QueueMode) {
    let (waiting, need, ids) = {
        let w = app.inner.read().await;
        let q: Vec<Uuid> = match mode {
            QueueMode::Ones => w.queue_1v1.iter().copied().collect(),
            QueueMode::Twos => w.queue_2v2.iter().copied().collect(),
        };
        (q.len(), mode.need(), q)
    };
    let msg = ServerMsg::Queued {
        mode,
        waiting,
        need,
    };
    for id in ids {
        send(app, id, &msg).await;
    }
}

async fn try_match(app: &App, mode: QueueMode) {
    loop {
        let need = mode.need();
        let group = {
            let mut w = app.inner.write().await;
            let q_len = match mode {
                QueueMode::Ones => w.queue_1v1.len(),
                QueueMode::Twos => w.queue_2v2.len(),
            };
            if q_len < need {
                return;
            }
            let mut group = Vec::with_capacity(need);
            for _ in 0..need {
                let id = match mode {
                    QueueMode::Ones => w.queue_1v1.pop_front(),
                    QueueMode::Twos => w.queue_2v2.pop_front(),
                };
                if let Some(id) = id {
                    if w.clients.contains_key(&id) {
                        group.push(id);
                    }
                }
            }
            if group.len() < need {
                // Put survivors back.
                for id in group.into_iter().rev() {
                    match mode {
                        QueueMode::Ones => w.queue_1v1.push_front(id),
                        QueueMode::Twos => w.queue_2v2.push_front(id),
                    }
                }
                return;
            }
            group
        };

        let room_id = Uuid::new_v4().to_string();
        let host = group[0];
        let (players, stage, stocks): (Vec<PeerInfo>, u8, u8) = {
            let w = app.inner.read().await;
            let host_client = w.clients.get(&host);
            let stage = host_client.map(|c| c.stage).unwrap_or(0);
            let stocks = host_client.map(|c| c.stocks).unwrap_or(3);
            let players: Vec<PeerInfo> = group
                .iter()
                .enumerate()
                .filter_map(|(i, id)| {
                    let c = w.clients.get(id)?;
                    let team = match mode {
                        QueueMode::Ones => i as u8,
                        QueueMode::Twos => {
                            if i < 2 {
                                0
                            } else {
                                1
                            }
                        }
                    };
                    Some(PeerInfo {
                        slot: i as u8,
                        name: c.name.clone(),
                        pick: c.pick,
                        team,
                    })
                })
                .collect();
            (players, stage, stocks)
        };

        {
            let mut w = app.inner.write().await;
            for (i, id) in group.iter().enumerate() {
                if let Some(c) = w.clients.get_mut(id) {
                    c.room = Some(room_id.clone());
                    c.slot = Some(i as u8);
                }
            }
            w.rooms.insert(
                room_id.clone(),
                Room {
                    id: room_id.clone(),
                    mode,
                    host,
                    members: group.clone(),
                },
            );
        }

        if let Some(room) = app.inner.read().await.rooms.get(&room_id) {
            tracing::info!(
                "matched {:?} room={} players={}",
                room.mode,
                room.id,
                group.len()
            );
        }

        for (i, id) in group.iter().enumerate() {
            send(
                app,
                *id,
                &ServerMsg::Matched {
                    room: room_id.clone(),
                    slot: i as u8,
                    host: *id == host,
                    mode,
                    players: players.clone(),
                    stage,
                    stocks,
                },
            )
            .await;
        }
    }
}

async fn cleanup(app: &App, id: Uuid) {
    depart(app, id, true).await;
}

/// Leave the queue and any room. `drop_client` is set when the socket closes.
async fn depart(app: &App, id: Uuid, drop_client: bool) {
    let (slot, members, host_slot) = {
        let mut w = app.inner.write().await;
        leave_queues(&mut w, id);
        let Some(c) = w.clients.get(&id) else {
            return;
        };
        let room_id = c.room.clone();
        let slot = c.slot;
        if drop_client {
            w.clients.remove(&id);
        } else if let Some(c) = w.clients.get_mut(&id) {
            c.room = None;
            c.slot = None;
        }
        let mut host_slot = None;
        let members = if let Some(rid) = room_id {
            if let Some(room) = w.rooms.get_mut(&rid) {
                room.members.retain(|m| *m != id);
                let leftover = room.members.clone();
                if leftover.is_empty() {
                    w.rooms.remove(&rid);
                    Vec::new()
                } else {
                    if room.host == id {
                        room.host = leftover[0];
                        let new_host = room.host;
                        host_slot = w.clients.get(&new_host).and_then(|c| c.slot);
                    }
                    leftover
                }
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };
        (slot, members, host_slot)
    };

    if let Some(slot) = slot {
        let msg = ServerMsg::PeerLeft { slot };
        for mid in &members {
            send(app, *mid, &msg).await;
        }
        if let Some(host) = host_slot {
            let msg = ServerMsg::Host { slot: host };
            for mid in members {
                send(app, mid, &msg).await;
            }
        }
    }
}
