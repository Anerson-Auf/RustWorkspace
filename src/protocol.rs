use serde::{Deserialize, Serialize};

pub const BAR: i32 = 42;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Mode {
    Auto,
    Managed,
    Embedded,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Managed => "Managed",
            Self::Embedded => "Embedded",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Item {
    pub id: usize,
    pub pid: u32,
    pub title: String,
    pub app: String,
    pub mode: Mode,
}

#[derive(Serialize, Deserialize)]
pub enum Request {
    Pick,
    Settings,
    Cancel,
    Attach(usize, u32, Mode),
    Select(usize),
    Move(usize, usize),
    Drag(usize),
    Step(i32),
    Detach(usize),
    Exit,
}

#[derive(Default, Serialize, Deserialize)]
pub struct View {
    pub settings: bool,
    pub tabs: Vec<Item>,
    pub active: Option<usize>,
    pub picker: Option<Vec<Item>>,
    pub error: Option<String>,
}
