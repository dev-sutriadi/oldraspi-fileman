mod render;
pub(crate) use render::{draw_icon, load_font, present, Fb, Out, Ui};

pub(crate) const ROW: i32 = 28;
pub(crate) const TOP: i32 = 104;
pub(crate) const BOT: i32 = 32;
pub(crate) const FONT_PX: f32 = 13.0;

pub(crate) const BG: u32 = 0xf5f7fa;
pub(crate) const BAR: u32 = 0xffffff;
pub(crate) const FG: u32 = 0x253247;
pub(crate) const DIM: u32 = 0x718096;
pub(crate) const SELBG: u32 = 0xe7efff;
pub(crate) const CURBG: u32 = 0xf0f4fa;
pub(crate) const ACCENT: u32 = 0x2864dc;
pub(crate) const BORDER: u32 = 0xe4e8ef;

