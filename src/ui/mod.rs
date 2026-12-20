mod render;
pub(super) use render::{draw_icon, load_font, present, Fb, Out, Ui};

const ROW: i32 = 28;
const TOP: i32 = 104;
const BOT: i32 = 32;
const FONT_PX: f32 = 13.0;

const BG: u32 = 0xf5f7fa;
const BAR: u32 = 0xffffff;
const FG: u32 = 0x253247;
const DIM: u32 = 0x718096;
const SELBG: u32 = 0xe7efff;
const CURBG: u32 = 0xf0f4fa;
const ACCENT: u32 = 0x2864dc;
const BORDER: u32 = 0xe4e8ef;

