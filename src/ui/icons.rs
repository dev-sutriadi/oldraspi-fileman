//! Ikon piksel 16x16 bergaya Windows NT, digambar langsung ke framebuffer.
use super::explorer::Act;
use super::render::*;

const WHITE: u32 = 0xffffff;
const YEL: u32 = 0xe04870;
const OLIVE: u32 = 0x7b0a2c;

pub(crate) fn draw_folder(fb: &mut Fb, x: i32, y: i32, open: bool, dis: bool) {
    let (ol, fill, hi) = if dis { (SH, FACE, SH) } else { (OLIVE, YEL, 0xf4a0b8) };
    fb.rect(x + 1, y + 3, 14, 11, ol);
    fb.rect(x + 2, y + 5, 12, 8, fill);
    fb.rect(x + 2, y + 4, 5, 1, fill);
    fb.rect(x + 2, y + 5, 12, 1, hi);
    if open {
        fb.rect(x + 2, y + 5, 12, 3, if dis { FACE } else { 0xb8143c });
        fb.rect(x + 4, y + 7, 11, 6, ol);
        fb.rect(x + 5, y + 8, 9, 4, fill);
    }
}

pub(crate) fn draw_file(fb: &mut Fb, x: i32, y: i32) {
    fb.rect(x + 3, y + 1, 10, 14, DK);
    fb.rect(x + 4, y + 2, 8, 12, WHITE);
    fb.rect(x + 9, y + 1, 4, 4, WHITE);
    fb.line(x + 9, y + 1, x + 12, y + 4, DK);
    fb.rect(x + 9, y + 1, 1, 4, DK);
    fb.rect(x + 9, y + 4, 4, 1, DK);
    for i in 0..4 {
        fb.rect(x + 5, y + 6 + i * 2, 6, 1, SH);
    }
}

/// Ikon berkas arsip (tar, tgz, zip, ...): kertas dengan pita hijau dan ritsleting.
pub(crate) fn draw_archive(fb: &mut Fb, x: i32, y: i32) {
    fb.rect(x + 3, y + 1, 10, 14, DK);
    fb.rect(x + 4, y + 2, 8, 12, WHITE);
    fb.rect(x + 4, y + 2, 8, 3, NAVY);
    // ritsleting di tengah: gigi hitam-putih bergantian
    for i in 0..5 {
        fb.rect(x + 7, y + 2 + i * 2, 1, 1, WHITE);
        fb.rect(x + 8, y + 3 + i * 2, 1, 1, WHITE);
        fb.rect(x + 7, y + 3 + i * 2, 1, 1, DK);
        fb.rect(x + 8, y + 2 + i * 2, 1, 1, DK);
    }
    // kepala ritsleting
    fb.rect(x + 6, y + 11, 4, 3, YEL);
    fb.bevel(x + 6, y + 11, 4, 3, OLIVE, OLIVE);
}

/// Ikon toolbar 16x16. Saat nonaktif: bentuk abu-abu dengan bayangan putih (gaya NT).
pub(crate) fn draw_tb_icon(fb: &mut Fb, a: Act, x: i32, y: i32, dis: bool) {
    if dis {
        tb_shape(fb, a, x + 1, y + 1, true, HI);
        tb_shape(fb, a, x, y, true, SH);
    } else {
        tb_shape(fb, a, x, y, false, DK);
    }
}

fn tb_shape(fb: &mut Fb, a: Act, x: i32, y: i32, dis: bool, ink: u32) {
    let c = |col: u32| if dis { ink } else { col };
    match a {
        Act::Back => {
            for k in 0..6 {
                fb.rect(x + 2 + k, y + 7 - k, 1, 2 + 2 * k, c(0x008000));
            }
            fb.rect(x + 8, y + 5, 6, 6, c(0x008000));
        }
        Act::Up => {
            draw_folder(fb, x, y + 2, false, dis);
            if dis {
                fb.rect(x + 6, y, 4, 1, ink);
            }
            for k in 0..5 {
                fb.rect(x + 7 - k, y + k, 2 * k + 2, 1, c(0x296931));
            }
            fb.rect(x + 6, y + 5, 4, 3, c(0x296931));
        }
        Act::Cut => {
            fb.line(x + 4, y + 1, x + 11, y + 10, c(DK));
            fb.line(x + 11, y + 1, x + 4, y + 10, c(DK));
            fb.rect(x + 2, y + 11, 4, 4, c(0x0000ff));
            fb.rect(x + 10, y + 11, 4, 4, c(0x0000ff));
            if !dis {
                fb.rect(x + 3, y + 12, 2, 2, FACE);
                fb.rect(x + 11, y + 12, 2, 2, FACE);
            }
        }
        Act::Copy => {
            fb.rect(x + 1, y + 1, 9, 11, c(DK));
            if !dis {
                fb.rect(x + 2, y + 2, 7, 9, WHITE);
            }
            fb.rect(x + 6, y + 4, 9, 11, c(DK));
            if !dis {
                fb.rect(x + 7, y + 5, 7, 9, WHITE);
                for i in 0..3 {
                    fb.rect(x + 8, y + 7 + i * 2, 5, 1, SH);
                }
            }
        }
        Act::Paste => {
            fb.rect(x + 1, y + 2, 12, 13, c(0x804000));
            fb.rect(x + 4, y + 0, 6, 4, c(SH));
            if !dis {
                fb.rect(x + 5, y + 1, 4, 2, FACE);
                fb.rect(x + 5, y + 5, 10, 10, DK);
                fb.rect(x + 6, y + 6, 8, 8, WHITE);
                for i in 0..3 {
                    fb.rect(x + 7, y + 8 + i * 2, 5, 1, SH);
                }
            } else {
                fb.rect(x + 5, y + 5, 10, 10, ink);
            }
        }
        Act::Trash => {
            for d in 0..2 {
                fb.line(x + 2 + d, y + 2, x + 12 + d, y + 12, c(DK));
                fb.line(x + 12 + d, y + 2, x + 2 + d, y + 12, c(DK));
            }
        }
        Act::NewDir => {
            draw_folder(fb, x, y + 1, false, dis);
            let s = c(0xb8143c);
            fb.rect(x + 11, y, 1, 6, s);
            fb.rect(x + 9, y + 2, 5, 1, s);
            fb.line(x + 9, y, x + 13, y + 4, s);
            fb.line(x + 13, y, x + 9, y + 4, s);
        }
        Act::NewFile => {
            draw_file(fb, x, y);
            let s = c(0xff0000);
            fb.rect(x + 12, y, 1, 6, s);
            fb.rect(x + 10, y + 2, 5, 1, s);
            fb.line(x + 10, y, x + 14, y + 4, s);
            fb.line(x + 14, y, x + 10, y + 4, s);
        }
        Act::Archive => {
            // kardus/arsip dengan resleting
            fb.rect(x + 1, y + 2, 14, 12, c(0x804000));
            if !dis {
                fb.rect(x + 2, y + 3, 12, 10, 0xc08040);
                fb.rect(x + 2, y + 3, 12, 3, 0xe0a060);
                fb.rect(x + 7, y + 3, 2, 10, FACE);
                for k in 0..5 {
                    fb.rect(x + 7 + (k % 2), y + 4 + k * 2, 1, 1, DK);
                }
            }
        }
        Act::Refresh => {
            let g = c(0x008000);
            // dua busur panah melingkar
            fb.line(x + 3, y + 6, x + 5, y + 3, g);
            fb.line(x + 5, y + 3, x + 9, y + 2, g);
            fb.line(x + 9, y + 2, x + 12, y + 4, g);
            fb.line(x + 12, y + 9, x + 10, y + 12, g);
            fb.line(x + 10, y + 12, x + 6, y + 13, g);
            fb.line(x + 6, y + 13, x + 3, y + 11, g);
            fb.rect(x + 10, y + 1, 5, 1, g);
            fb.rect(x + 14, y + 1, 1, 4, g);
            fb.rect(x + 1, y + 11, 1, 4, g);
            fb.rect(x + 1, y + 14, 5, 1, g);
        }
        _ => {}
    }
}

