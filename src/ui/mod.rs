//! Antarmuka gaya Explorer Windows NT 4: framebuffer CPU, ikon piksel, dan jendela utama.
mod explorer;
mod icons;
mod render;

pub(crate) use explorer::App;
pub(crate) use render::{present, Fb, Out, Ui};
