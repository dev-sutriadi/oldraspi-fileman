mod render;
pub(super) use render::{draw_icon, load_font, present, Fb, Out, Ui};

pub(super) const ROW: i32 = 28;
pub(super) const TOP: i32 = 104;
pub(super) const BOT: i32 = 32;
pub(super) const FONT_PX: f32 = 13.0;

pub(super) const BG: u32 = 0xf5f7fa;
pub(super) const BAR: u32 = 0xffffff;
pub(super) const FG: u32 = 0x253247;
pub(super) const DIM: u32 = 0x718096;
pub(super) const SELBG: u32 = 0xe7efff;
pub(super) const CURBG: u32 = 0xf0f4fa;
pub(super) const ACCENT: u32 = 0x2864dc;
pub(super) const BORDER: u32 = 0xe4e8ef;

