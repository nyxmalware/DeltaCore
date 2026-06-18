pub fn set_cursor(row: usize, col: usize) {
    crate::print!("\x1b[{};{}H", row, col);
}

pub fn set_color(fg: u8, bg: u8, bold: bool) {
    // ANSI color code mapping:
    // fg is 0-7, bg is 0-7
    if bold {
        crate::print!("\x1b[1;{};{}m", 30 + (fg & 7), 40 + (bg & 7));
    } else {
        crate::print!("\x1b[0;{};{}m", 30 + (fg & 7), 40 + (bg & 7));
    }
}

pub fn clear() {
    crate::print!("\x1b[2J");
}

pub fn draw_box(row: usize, col: usize, w: usize, h: usize, title: &str) {
    if w < 2 || h < 2 {
        return;
    }
    
    // Top border
    set_cursor(row, col);
    crate::print!("┌");
    for _ in 0..(w - 2) {
        crate::print!("─");
    }
    crate::print!("┐");

    // Side borders
    for r in 1..(h - 1) {
        set_cursor(row + r, col);
        crate::print!("│");
        set_cursor(row + r, col + w - 1);
        crate::print!("│");
    }

    // Bottom border
    set_cursor(row + h - 1, col);
    crate::print!("└");
    for _ in 0..(w - 2) {
        crate::print!("─");
    }
    crate::print!("┘");

    // Title
    if !title.is_empty() && title.len() < w - 2 {
        set_cursor(row, col + (w - title.len()) / 2);
        crate::print!(" {} ", title);
    }
}

pub fn draw_double_box(row: usize, col: usize, w: usize, h: usize, title: &str) {
    if w < 2 || h < 2 {
        return;
    }
    
    // Top border
    set_cursor(row, col);
    crate::print!("╔");
    for _ in 0..(w - 2) {
        crate::print!("═");
    }
    crate::print!("╗");

    // Side borders
    for r in 1..(h - 1) {
        set_cursor(row + r, col);
        crate::print!("║");
        set_cursor(row + r, col + w - 1);
        crate::print!("║");
    }

    // Bottom border
    set_cursor(row + h - 1, col);
    crate::print!("╚");
    for _ in 0..(w - 2) {
        crate::print!("═");
    }
    crate::print!("╝");

    // Title
    if !title.is_empty() && title.len() < w - 2 {
        set_cursor(row, col + (w - title.len()) / 2);
        crate::print!(" {} ", title);
    }
}
