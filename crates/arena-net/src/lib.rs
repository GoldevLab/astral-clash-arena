//! Shared matchmaking + fight sync protocol (JSON over WebSocket).

use serde::{Deserialize, Serialize};

pub const MAX_PLAYERS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueueMode {
    #[default]
    #[serde(rename = "1v1")]
    Ones,
    #[serde(rename = "2v2")]
    Twos,
}

impl QueueMode {
    pub fn need(self) -> usize {
        match self {
            QueueMode::Ones => 2,
            QueueMode::Twos => 4,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            QueueMode::Ones => "1V1 ONLINE",
            QueueMode::Twos => "2V2 ONLINE",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ClientMsg {
    Queue {
        mode: QueueMode,
        #[serde(default)]
        name: String,
        #[serde(default)]
        pick: u8,
        /// Host stage index. Guests read it back on `Matched`.
        #[serde(default)]
        stage: u8,
        #[serde(default)]
        stocks: u8,
    },
    Cancel,
    /// Guest → host (via server): this slot's input for the next sim step.
    Input {
        frame: u32,
        bits: u16,
        mx: f32,
    },
    /// Host → guests (via server): compact fighter snapshot.
    State {
        frame: u32,
        fighters: Vec<FighterSnap>,
        clock: f32,
        #[serde(default)]
        shots: Vec<ShotSnap>,
        #[serde(default)]
        stage: u8,
        #[serde(default)]
        stocks: u8,
    },
    Ping {
        ts: f64,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ServerMsg {
    Welcome {
        id: String,
    },
    Queued {
        mode: QueueMode,
        waiting: usize,
        need: usize,
    },
    Matched {
        room: String,
        slot: u8,
        host: bool,
        mode: QueueMode,
        players: Vec<PeerInfo>,
        #[serde(default)]
        stage: u8,
        #[serde(default)]
        stocks: u8,
    },
    PeerInput {
        slot: u8,
        frame: u32,
        bits: u16,
        mx: f32,
    },
    PeerState {
        frame: u32,
        fighters: Vec<FighterSnap>,
        clock: f32,
        #[serde(default)]
        shots: Vec<ShotSnap>,
        #[serde(default)]
        stage: u8,
        #[serde(default)]
        stocks: u8,
    },
    PeerLeft {
        slot: u8,
    },
    /// The room host changed. `slot` is the new host.
    Host {
        slot: u8,
    },
    Error {
        message: String,
    },
    Pong {
        ts: f64,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PeerInfo {
    pub slot: u8,
    pub name: String,
    pub pick: u8,
    pub team: u8,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct FighterSnap {
    pub slot: u8,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub percent: f32,
    pub stocks: u8,
    pub face: i8,
    pub alive: bool,
    pub action: u8,
    pub anim: f32,
    /// `MoveKind` while attacking. Older hosts omit it and guests keep jab.
    #[serde(default)]
    pub kind: u8,
    /// Shield durability while the guard is up. 0 means the shield is down.
    #[serde(default)]
    pub shield: f32,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct ShotSnap {
    pub owner: u8,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub radius: f32,
    pub age: f32,
}

/// Pack / unpack `arena::fighter::Input` edge+held flags into 16 bits.
#[derive(Clone, Copy, Debug, Default)]
pub struct InputBits;

impl InputBits {
    pub const UP: u16 = 1 << 0;
    pub const JUMP: u16 = 1 << 1;
    pub const JUMP_HELD: u16 = 1 << 2;
    pub const DOWN: u16 = 1 << 3;
    pub const ATTACK: u16 = 1 << 4;
    pub const ATTACK_HELD: u16 = 1 << 5;
    pub const DODGE: u16 = 1 << 6;
    pub const SHIELD: u16 = 1 << 7;
    pub const GRAB: u16 = 1 << 8;
    pub const SPECIAL: u16 = 1 << 9;
    pub const SPRINT: u16 = 1 << 10;
    pub const SLIDE: u16 = 1 << 11;
}

pub fn encode_json(msg: &impl Serialize) -> String {
    serde_json::to_string(msg).unwrap_or_else(|_| "{\"t\":\"error\",\"message\":\"encode\"}".into())
}

pub fn decode_client(s: &str) -> Option<ClientMsg> {
    serde_json::from_str(s).ok()
}

pub fn decode_server(s: &str) -> Option<ServerMsg> {
    serde_json::from_str(s).ok()
}
