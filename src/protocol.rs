#[path = "layout.rs"]
pub mod layout;
use layout::{Axis, DropAt, Layout};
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
    PickIn(usize),
    Split(Axis),
    Merge(usize),
    Flatten,
    Nudge(bool),
    Dock(usize, usize, DropAt),
    Resize(usize, u16, bool),
    Settings,
    Cancel,
    Choose(usize, usize, u32, Mode),
    Attach(usize, u32, Mode),
    Select(usize),
    StepIn(usize, i32),
    Drag(usize),
    CancelDrag,
    Step(i32),
    Detach(usize),
    Exit,
}

#[derive(Default, Serialize, Deserialize)]
pub struct View {
    pub settings: bool,
    pub tabs: Vec<Item>,
    pub layout: Layout,
    pub splitting: Option<Axis>,
    pub picker: Option<Vec<Item>>,
    pub error: Option<String>,
}
