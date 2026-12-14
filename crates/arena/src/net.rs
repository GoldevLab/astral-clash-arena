//! Browser WebSocket client for LoL-style matchmaking + fight relay.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use crate::fighter::Input;
#[cfg(target_arch = "wasm32")]
use arena_net::decode_server;
use arena_net::{
    encode_json, ClientMsg, FighterSnap, InputBits, PeerInfo, QueueMode, ServerMsg, ShotSnap,
};

/// Latest host snapshot kept by a guest: frame, fighters, clock, shots, stage, stocks.
pub type HostState = (u32, Vec<FighterSnap>, f32, Vec<ShotSnap>, u8, u8);

#[derive(Clone, Debug, Default)]
pub struct OnlineSession {
    pub mode: QueueMode,
    pub slot: u8,
    pub host: bool,
    pub room: String,
    pub players: Vec<PeerInfo>,
    pub waiting: usize,
    pub need: usize,
    pub matched: bool,
    pub frame: u32,
    /// Latest remote inputs by slot (for host).
    pub remote_input: [Option<(u16, f32)>; 4],
    /// Latest host snapshot (for guests). Kept until a newer frame arrives.
    pub last_state: Option<HostState>,
    /// Stage and stocks the host queued. Guests copy them when the match boots.
    pub stage: u8,
    pub stocks: u8,
    pub peer_left: Option<u8>,
    pub status: String,
    /// True while actively searching (Welcome must not clobber this).
    pub searching: bool,
    /// Set when this client is promoted to host. The fight loop toasts it once.
    pub host_notice: bool,
}

pub struct NetClient {
    #[cfg(target_arch = "wasm32")]
    socket: Option<web_sys::WebSocket>,
    #[cfg(target_arch = "wasm32")]
    ready: Rc<RefCell<bool>>,
    #[cfg(target_arch = "wasm32")]
    outbox: Rc<RefCell<VecDeque<String>>>,
    inbox: Rc<RefCell<VecDeque<ServerMsg>>>,
    pub session: OnlineSession,
    pub connected: bool,
    ping_accum: f32,
}

impl Default for NetClient {
    fn default() -> Self {
        Self::new()
    }
}

impl NetClient {
    pub fn new() -> Self {
        Self {
            #[cfg(target_arch = "wasm32")]
            socket: None,
            #[cfg(target_arch = "wasm32")]
            ready: Rc::new(RefCell::new(false)),
            #[cfg(target_arch = "wasm32")]
            outbox: Rc::new(RefCell::new(VecDeque::new())),
            inbox: Rc::new(RefCell::new(VecDeque::new())),
            session: OnlineSession::default(),
            connected: false,
            ping_accum: 0.0,
        }
    }

    pub fn match_url() -> String {
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(win) = web_sys::window() {
                if let Ok(loc) = win.location().href() {
                    if let Ok(url) = web_sys::Url::new(&loc) {
                        let proto = if url.protocol() == "https:" {
                            "wss:"
                        } else {
                            "ws:"
                        };
                        let host = url.host();
                        return format!("{proto}//{host}/match/ws");
                    }
                }
            }
            "ws://127.0.0.1:3001/ws".into()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            std::env::var("ARENA_MATCH_URL").unwrap_or_else(|_| "ws://127.0.0.1:3001/ws".into())
        }
    }

    pub fn connect_and_queue(
        &mut self,
        mode: QueueMode,
        name: &str,
        pick: u8,
        stage: u8,
        stocks: u8,
    ) {
        self.session = OnlineSession {
            mode,
            need: mode.need(),
            searching: true,
            stage,
            stocks,
            status: format!("Connecting for {}…", mode.label()),
            ..OnlineSession::default()
        };
        self.ping_accum = 0.0;
        let url = Self::match_url();
        self.connect(&url);
        self.send(&ClientMsg::Queue {
            mode,
            name: name.into(),
            pick,
            stage,
            stocks,
        });
    }

    pub fn cancel(&mut self) {
        self.send(&ClientMsg::Cancel);
        self.session.status = "Cancelled".into();
        self.session.matched = false;
        self.session.searching = false;
        self.close();
    }

    /// Keepalive while queueing or fighting so proxies don't drop the socket.
    pub fn tick_keepalive(&mut self, dt: f32) {
        if !self.connected {
            return;
        }
        self.ping_accum += dt;
        if self.ping_accum >= 8.0 {
            self.ping_accum = 0.0;
            self.send(&ClientMsg::Ping { ts: 0.0 });
        }
    }

    pub fn poll(&mut self) {
        let mut inbox = self.inbox.borrow_mut();
        while let Some(msg) = inbox.pop_front() {
            match msg {
                ServerMsg::Welcome { .. } => {
                    self.connected = true;
                    if !self.session.searching && !self.session.matched {
                        self.session.status = "Connected".into();
                    } else if self.session.searching
                        && self.session.status.starts_with("Connecting")
                    {
                        self.session.status = format!("Searching {}…", self.session.mode.label());
                    }
                }
                ServerMsg::Queued {
                    mode,
                    waiting,
                    need,
                } => {
                    self.session.mode = mode;
                    self.session.waiting = waiting;
                    self.session.need = need;
                    self.session.searching = true;
                    self.session.status =
                        format!("Searching {}… {}/{}", mode.label(), waiting, need);
                }
                ServerMsg::Matched {
                    room,
                    slot,
                    host,
                    mode,
                    players,
                    stage,
                    stocks,
                } => {
                    self.session.mode = mode;
                    self.session.room = room;
                    self.session.slot = slot;
                    self.session.host = host;
                    self.session.players = players;
                    self.session.stage = stage;
                    if stocks > 0 {
                        self.session.stocks = stocks;
                    }
                    self.session.matched = true;
                    self.session.searching = false;
                    self.session.status = if host {
                        "Matched — you are HOST".into()
                    } else {
                        "Matched — joining".into()
                    };
                }
                ServerMsg::PeerInput { slot, bits, mx, .. } => {
                    if (slot as usize) < self.session.remote_input.len() {
                        self.session.remote_input[slot as usize] = Some((bits, mx));
                    }
                }
                ServerMsg::PeerState {
                    frame,
                    fighters,
                    clock,
                    shots,
                    stage,
                    stocks,
                } => {
                    let newer = self
                        .session
                        .last_state
                        .as_ref()
                        .map(|(f, _, _, _, _, _)| frame >= *f)
                        .unwrap_or(true);
                    if newer {
                        self.session.last_state =
                            Some((frame, fighters, clock, shots, stage, stocks));
                    }
                }
                ServerMsg::PeerLeft { slot } => {
                    self.session.peer_left = Some(slot);
                    self.session.status = format!("Player {slot} left");
                }
                ServerMsg::Host { slot } => {
                    let now_host = self.session.slot == slot;
                    if now_host && !self.session.host {
                        self.session.host_notice = true;
                    }
                    self.session.host = now_host;
                    self.session.status = if now_host {
                        "You are HOST".into()
                    } else {
                        format!("Host is player {slot}")
                    };
                }
                ServerMsg::Error { message } => {
                    self.session.status = message;
                    self.session.searching = false;
                }
                ServerMsg::Pong { .. } => {}
            }
        }
    }

    pub fn send_input(&self, frame: u32, input: &Input) {
        let bits = pack_input(input);
        self.send(&ClientMsg::Input {
            frame,
            bits,
            mx: input.move_x,
        });
    }

    pub fn send_state(
        &self,
        frame: u32,
        fighters: &[FighterSnap],
        clock: f32,
        shots: Vec<ShotSnap>,
        stage: u8,
        stocks: u8,
    ) {
        self.send(&ClientMsg::State {
            frame,
            fighters: fighters.to_vec(),
            clock,
            shots,
            stage,
            stocks,
        });
    }

    fn send(&self, msg: &ClientMsg) {
        let json = encode_json(msg);
        #[cfg(target_arch = "wasm32")]
        {
            if *self.ready.borrow() {
                if let Some(ws) = &self.socket {
                    let _ = ws.send_with_str(&json);
                }
            } else {
                self.outbox.borrow_mut().push_back(json);
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = json; // native online client not wired yet
        }
    }

    fn close(&mut self) {
        #[cfg(target_arch = "wasm32")]
        {
            *self.ready.borrow_mut() = false;
            self.outbox.borrow_mut().clear();
            if let Some(ws) = self.socket.take() {
                let _ = ws.close();
            }
        }
        self.connected = false;
    }

    #[cfg(target_arch = "wasm32")]
    fn connect(&mut self, url: &str) {
        use wasm_bindgen::closure::Closure;
        use wasm_bindgen::JsCast;

        self.close();
        let Ok(ws) = web_sys::WebSocket::new(url) else {
            self.session.status = "WebSocket failed".into();
            self.session.searching = false;
            return;
        };
        ws.set_binary_type(web_sys::BinaryType::Arraybuffer);

        let inbox = self.inbox.clone();
        let onmessage = Closure::wrap(Box::new(move |e: web_sys::MessageEvent| {
            if let Some(text) = e.data().as_string() {
                if let Some(msg) = decode_server(&text) {
                    inbox.borrow_mut().push_back(msg);
                }
            }
        }) as Box<dyn FnMut(_)>);
        ws.set_onmessage(Some(onmessage.as_ref().unchecked_ref()));
        onmessage.forget();

        let inbox2 = self.inbox.clone();
        let onerror = Closure::wrap(Box::new(move |_e: web_sys::Event| {
            inbox2.borrow_mut().push_back(ServerMsg::Error {
                message: "Connection error — retry from title".into(),
            });
        }) as Box<dyn FnMut(_)>);
        ws.set_onerror(Some(onerror.as_ref().unchecked_ref()));
        onerror.forget();

        let inbox3 = self.inbox.clone();
        let ready_flag = self.ready.clone();
        let onclose = Closure::wrap(Box::new(move |_e: web_sys::CloseEvent| {
            *ready_flag.borrow_mut() = false;
            inbox3.borrow_mut().push_back(ServerMsg::Error {
                message: "Disconnected from matchmaking".into(),
            });
        }) as Box<dyn FnMut(_)>);
        ws.set_onclose(Some(onclose.as_ref().unchecked_ref()));
        onclose.forget();

        let ready = self.ready.clone();
        let outbox = self.outbox.clone();
        let ws_open = ws.clone();
        let onopen = Closure::wrap(Box::new(move |_e: web_sys::Event| {
            *ready.borrow_mut() = true;
            let mut q = outbox.borrow_mut();
            while let Some(msg) = q.pop_front() {
                let _ = ws_open.send_with_str(&msg);
            }
        }) as Box<dyn FnMut(_)>);
        ws.set_onopen(Some(onopen.as_ref().unchecked_ref()));
        onopen.forget();

        self.socket = Some(ws);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn connect(&mut self, _url: &str) {
        self.session.status = "Online play is available in the WebGPU PWA build".into();
        self.session.searching = false;
    }
}

pub fn pack_input(i: &Input) -> u16 {
    let mut b = 0u16;
    if i.up {
        b |= InputBits::UP;
    }
    if i.jump {
        b |= InputBits::JUMP;
    }
    if i.jump_held {
        b |= InputBits::JUMP_HELD;
    }
    if i.down {
        b |= InputBits::DOWN;
    }
    if i.attack {
        b |= InputBits::ATTACK;
    }
    if i.attack_held {
        b |= InputBits::ATTACK_HELD;
    }
    if i.dodge {
        b |= InputBits::DODGE;
    }
    if i.shield {
        b |= InputBits::SHIELD;
    }
    if i.grab {
        b |= InputBits::GRAB;
    }
    if i.special {
        b |= InputBits::SPECIAL;
    }
    if i.sprint {
        b |= InputBits::SPRINT;
    }
    if i.slide {
        b |= InputBits::SLIDE;
    }
    b
}

pub fn unpack_input(bits: u16, mx: f32) -> Input {
    Input {
        move_x: mx.clamp(-1.0, 1.0),
        up: bits & InputBits::UP != 0,
        jump: bits & InputBits::JUMP != 0,
        jump_held: bits & InputBits::JUMP_HELD != 0,
        down: bits & InputBits::DOWN != 0,
        attack: bits & InputBits::ATTACK != 0,
        attack_held: bits & InputBits::ATTACK_HELD != 0,
        dodge: bits & InputBits::DODGE != 0,
        shield: bits & InputBits::SHIELD != 0,
        grab: bits & InputBits::GRAB != 0,
        special: bits & InputBits::SPECIAL != 0,
        sprint: bits & InputBits::SPRINT != 0,
        slide: bits & InputBits::SLIDE != 0,
    }
}

pub fn merge_inputs(a: Input, b: Input) -> Input {
    Input {
        move_x: if a.move_x.abs() >= b.move_x.abs() {
            a.move_x
        } else {
            b.move_x
        },
        up: a.up || b.up,
        jump: a.jump || b.jump,
        jump_held: a.jump_held || b.jump_held,
        down: a.down || b.down,
        attack: a.attack || b.attack,
        attack_held: a.attack_held || b.attack_held,
        dodge: a.dodge || b.dodge,
        shield: a.shield || b.shield,
        grab: a.grab || b.grab,
        special: a.special || b.special,
        sprint: a.sprint || b.sprint,
        slide: a.slide || b.slide,
    }
}
