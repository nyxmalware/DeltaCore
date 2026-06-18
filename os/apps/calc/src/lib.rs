#![no_std]

extern crate alloc;

pub mod calc;

use alloc::string::String;
use alloc::string::ToString;
use alloc::vec::Vec;
use solar_std::{print, println};

use core::alloc::{GlobalAlloc, Layout};

struct DummyAllocator;

unsafe impl GlobalAlloc for DummyAllocator {
    unsafe fn alloc(&self, _layout: Layout) -> *mut u8 {
        core::ptr::null_mut()
    }
    unsafe fn dealloc(&self, _ptr: *mut u8, _layout: Layout) {}
}

#[global_allocator]
static ALLOCATOR: DummyAllocator = DummyAllocator;

#[derive(Clone, Copy, PartialEq)]
enum Lang {
    En,
    Ru,
}

struct Messages {
    title: &'static str,
    subtitle: &'static str,
    expr_title: &'static str,
    result_title: &'static str,
    error_title: &'static str,
    history_title: &'static str,
    placeholder: &'static str,
    waiting: &'static str,
    no_history: &'static str,
    help_bar: &'static str,
}

impl Messages {
    fn new(lang: Lang) -> Self {
        match lang {
            Lang::En => Messages {
                title: " TUI Calculator ",
                subtitle: " by Halifolium Studio ",
                expr_title: " Expression ",
                result_title: " Result ",
                error_title: " Error ",
                history_title: " History ",
                placeholder: "Type expression here...",
                waiting: "Waiting for input...",
                no_history: " No history yet",
                help_bar: "Tab: Lang | ?: Help | Esc: Clear/Quit | Enter: Calc | Up/Down: Hist",
            },
            Lang::Ru => Messages {
                title: " TUI Калькулятор ",
                subtitle: " от Halifolium Studio ",
                expr_title: " Выражение ",
                result_title: " Результат ",
                error_title: " Ошибка ",
                history_title: " История ",
                placeholder: "Введите выражение...",
                waiting: "Ожидание ввода...",
                no_history: " История пуста",
                help_bar: "Tab: Язык | ?: Помощь | Esc: Очистить/Выход | Enter: Считать | Up/Down: Ист",
            }
        }
    }
}

fn add_decimal_separators(s: &str) -> String {
    if let Some(dot_pos) = s.find('.') {
        let int_part = &s[..dot_pos];
        let frac_part = &s[dot_pos..];
        let neg = int_part.starts_with('-');
        let digits = if neg { &int_part[1..] } else { int_part };
        let mut result = String::new();
        if neg {
            result.push('-');
        }
        let chars: Vec<char> = digits.chars().collect();
        for (i, ch) in chars.iter().enumerate() {
            if i > 0 && (chars.len() - i) % 3 == 0 {
                result.push(' ');
            }
            result.push(*ch);
        }
        result.push_str(frac_part);
        result
    } else {
        let neg = s.starts_with('-');
        let digits = if neg { &s[1..] } else { s };
        let mut result = String::new();
        if neg {
            result.push('-');
        }
        let chars: Vec<char> = digits.chars().collect();
        for (i, ch) in chars.iter().enumerate() {
            if i > 0 && (chars.len() - i) % 3 == 0 {
                result.push(' ');
            }
            result.push(*ch);
        }
        result
    }
}

fn format_number(n: f64) -> String {
    let abs_n = if n < 0.0 { -n } else { n };
    let fract = n - (n as i64 as f64);
    if fract == 0.0 && abs_n < 1e15 {
        alloc::format!("{}", n as i64)
    } else {
        let mut s = alloc::format!("{:.10}", n);
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
        add_decimal_separators(&s)
    }
}

fn draw_help_modal(lang: Lang) {
    solar_std::tui::draw_double_box(2, 10, 60, 19, if matches!(lang, Lang::En) { " Help & Documentation " } else { " Справка и Документация " });
    
    let is_en = matches!(lang, Lang::En);
    
    solar_std::tui::set_cursor(4, 12);
    solar_std::tui::set_color(3, 0, true); // Yellow
    print!("{}", if is_en { "Operators:" } else { "Операторы:" });
    print!("\x1b[0m");
    
    solar_std::tui::set_cursor(5, 14);
    print!("{}", if is_en { "+ - * / % ^  : Basic Math" } else { "+ - * / % ^  : Базовая математика" });
    solar_std::tui::set_cursor(6, 14);
    print!("{}", if is_en { "sqrt(x)      : Square Root" } else { "sqrt(x)      : Квадратный корень" });
    solar_std::tui::set_cursor(7, 14);
    print!("{}", if is_en { "pi, e        : Constants" } else { "pi, e        : Константы" });
    
    solar_std::tui::set_cursor(9, 12);
    solar_std::tui::set_color(3, 0, true); // Yellow
    print!("{}", if is_en { "Features:" } else { "Возможности:" });
    print!("\x1b[0m");
    
    solar_std::tui::set_cursor(10, 14);
    print!("{}", if is_en { "Implicit multiplication: 2(3+4) = 14" } else { "Неявное умножение: 2(3+4) = 14" });
    solar_std::tui::set_cursor(11, 14);
    print!("{}", if is_en { "Live preview of results while typing" } else { "Предпросмотр результата на лету" });
    solar_std::tui::set_cursor(12, 14);
    print!("{}", if is_en { "Up/Down arrows to load history" } else { "Стрелки Вверх/Вниз для истории" });
    
    solar_std::tui::set_cursor(14, 12);
    solar_std::tui::set_color(3, 0, true); // Yellow
    print!("{}", if is_en { "Keybindings:" } else { "Горячие клавиши:" });
    print!("\x1b[0m");
    
    solar_std::tui::set_cursor(15, 14);
    print!("{}", if is_en { "Tab      : Toggle EN/RU language" } else { "Tab      : Сменить язык EN/RU" });
    solar_std::tui::set_cursor(16, 14);
    print!("{}", if is_en { "?        : Toggle this Help screen" } else { "?        : Открыть/закрыть справку" });
    solar_std::tui::set_cursor(17, 14);
    print!("{}", if is_en { "Esc      : Clear input / Exit" } else { "Esc      : Очистить ввод / Выход" });
    solar_std::tui::set_cursor(18, 14);
    print!("{}", if is_en { "Enter    : Calculate expression" } else { "Enter    : Считать выражение" });
    
    solar_std::tui::set_cursor(20, 12);
    solar_std::tui::set_color(2, 0, true); // Green
    print!("{}", if is_en { "Press any key to close help..." } else { "Нажмите любую клавишу для закрытия..." });
    print!("\x1b[0m");
}

#[derive(PartialEq, Clone, Copy)]
enum KeyEvent {
    Char(char),
    Up,
    Down,
    Right,
    Left,
    Esc,
    Tab,
    None,
}

fn read_key_event() -> KeyEvent {
    let ch = solar_std::syscall::sys_read_byte();
    if ch == 0 {
        return KeyEvent::None;
    }
    
    if ch == 27 {
        let mut rest = [0u8; 2];
        let res = unsafe {
            solar_std::syscall::syscall3(
                solar_std::syscall::SyscallNumber::Read as u64,
                0,
                rest.as_mut_ptr() as u64,
                2,
            )
        };
        if res == 2 && rest[0] == b'[' {
            match rest[1] {
                b'A' => return KeyEvent::Up,
                b'B' => return KeyEvent::Down,
                b'C' => return KeyEvent::Right,
                b'D' => return KeyEvent::Left,
                _ => {}
            }
        }
        return KeyEvent::Esc;
    }
    
    if ch == b'\t' {
        return KeyEvent::Tab;
    }
    
    KeyEvent::Char(ch as char)
}

#[no_mangle]
pub extern "C" fn run_calculator() {
    let mut input = String::new();
    let mut cursor = 0;
    let mut result = String::new();
    let mut error: Option<String> = None;
    let mut history: Vec<(String, String)> = Vec::new();
    let mut history_browse: Option<usize> = None;
    let mut history_draft = String::new();
    let mut lang = Lang::En;
    let mut show_help = false;
    
    let mut needs_redraw = true;
    
    loop {
        if needs_redraw {
            solar_std::tui::clear();
            if show_help {
                draw_help_modal(lang);
            } else {
                let m = Messages::new(lang);
                
                // Outer Box
                solar_std::tui::draw_double_box(0, 0, 80, 24, m.title);
                
                // Subtitle / Banner
                solar_std::tui::set_cursor(1, 24);
                solar_std::tui::set_color(8, 0, false); // Gray
                print!("{}", m.subtitle);
                print!("\x1b[0m");
                
                // Expression Box
                solar_std::tui::draw_box(3, 2, 76, 3, m.expr_title);
                
                // Draw input text
                solar_std::tui::set_cursor(4, 3);
                if input.is_empty() {
                    solar_std::tui::set_color(8, 0, false); // Gray placeholder
                    print!("{}", m.placeholder);
                    print!("\x1b[0m");
                } else {
                    let display_width = 72;
                    let start_idx = if cursor >= display_width {
                        cursor - display_width + 1
                    } else {
                        0
                    };
                    let end_idx = (start_idx + display_width).min(input.len());
                    print!("{}", &input[start_idx..end_idx]);
                }
                
                // Result Box
                let has_error = error.is_some();
                solar_std::tui::draw_box(6, 2, 76, 3, if has_error { m.error_title } else { m.result_title });
                solar_std::tui::set_cursor(7, 4);
                if let Some(ref err_msg) = error {
                    solar_std::tui::set_color(4, 0, true); // Red for error
                    print!("{}", err_msg);
                    print!("\x1b[0m");
                } else if !result.is_empty() {
                    solar_std::tui::set_color(2, 0, true); // Green for result
                    print!("= {}", result);
                    print!("\x1b[0m");
                } else {
                    // Live preview while typing
                    let preview = if input.trim().is_empty() {
                        None
                    } else {
                        match calc::evaluate(&input) {
                            Ok(val) => Some(format_number(val)),
                            Err(_) => None,
                        }
                    };
                    if let Some(ref prev_val) = preview {
                        solar_std::tui::set_color(8, 0, false); // Gray preview
                        print!("= {}", prev_val);
                        print!("\x1b[0m");
                    } else {
                        solar_std::tui::set_color(8, 0, false); // Gray waiting
                        print!("{}", m.waiting);
                        print!("\x1b[0m");
                    }
                }
                
                // History Box
                solar_std::tui::draw_box(9, 2, 76, 13, m.history_title);
                if history.is_empty() {
                    solar_std::tui::set_cursor(15, 32);
                    solar_std::tui::set_color(8, 0, false); // Gray
                    print!("{}", m.no_history);
                    print!("\x1b[0m");
                } else {
                    let start_y = 10;
                    let max_lines = 11;
                    let history_len = history.len();
                    let print_count = history_len.min(max_lines);
                    for i in 0..print_count {
                        let hist_idx = history_len - print_count + i;
                        let (h_expr, h_res) = &history[hist_idx];
                        
                        solar_std::tui::set_cursor(start_y + i, 4);
                        let is_selected = Some(history_len - 1 - hist_idx) == history_browse;
                        if is_selected {
                            solar_std::tui::set_color(3, 0, true); // Yellow marker
                            print!(" > ");
                        } else {
                            print!("   ");
                        }
                        
                        solar_std::tui::set_color(6, 0, false); // Cyan expr
                        print!("{}", h_expr);
                        print!("\x1b[0m");
                        print!(" = ");
                        solar_std::tui::set_color(2, 0, true); // Green result
                        print!("{}", h_res);
                        print!("\x1b[0m");
                    }
                }
                
                // Help / Footer bar
                solar_std::tui::set_cursor(22, 4);
                solar_std::tui::set_color(8, 0, false); // Gray
                print!("{}", m.help_bar);
                print!("\x1b[0m");
                
                // Set cursor position for hardware cursor
                let display_width = 72;
                let start_idx = if cursor >= display_width {
                    cursor - display_width + 1
                } else {
                    0
                };
                solar_std::tui::set_cursor(4, 3 + (cursor - start_idx));
            }
            needs_redraw = false;
        }
        
        // Wait for key event
        let key = read_key_event();
        if key != KeyEvent::None {
            needs_redraw = true;
            
            if show_help {
                show_help = false;
                continue;
            }
            
            match key {
                KeyEvent::Esc => {
                    if !input.is_empty() {
                        input.clear();
                        cursor = 0;
                        result.clear();
                        error = None;
                        if history_browse.is_some() {
                            history_browse = None;
                            history_draft.clear();
                        }
                    } else {
                        // Exit calc TUI userspace
                        solar_std::tui::clear();
                        return;
                    }
                }
                KeyEvent::Tab => {
                    lang = match lang {
                        Lang::En => Lang::Ru,
                        Lang::Ru => Lang::En,
                    };
                }
                KeyEvent::Char('?') => {
                    show_help = true;
                }
                KeyEvent::Char(c) => {
                    if c == '\x08' || c == '\x7f' {
                        if cursor > 0 {
                            if history_browse.is_some() {
                                history_browse = None;
                                history_draft.clear();
                            }
                            cursor -= 1;
                            input.remove(cursor);
                            result.clear();
                            error = None;
                        }
                    } else if c == '\n' || c == '\r' {
                        if !input.trim().is_empty() {
                            match calc::evaluate(&input) {
                                Ok(val) => {
                                    let formatted = format_number(val);
                                    result = formatted.clone();
                                    error = None;
                                    
                                    let expr_to_save = input.trim().to_string();
                                    let is_dup = history.last().map_or(false, |(e, _)| e == &expr_to_save);
                                    if !is_dup {
                                        history.push((expr_to_save, formatted.clone()));
                                    }
                                    
                                    input = formatted;
                                    cursor = input.len();
                                    history_browse = None;
                                    history_draft.clear();
                                }
                                Err(e) => {
                                    error = Some(e.message);
                                    result.clear();
                                }
                            }
                        }
                    } else if c.is_ascii_graphic() || c == ' ' {
                        if history_browse.is_some() {
                            history_browse = None;
                            history_draft.clear();
                        }
                        if input.len() < 256 {
                            input.insert(cursor, c);
                            cursor += 1;
                            result.clear();
                            error = None;
                        }
                    }
                }
                KeyEvent::Left => {
                    if cursor > 0 {
                        cursor -= 1;
                    }
                }
                KeyEvent::Right => {
                    if cursor < input.len() {
                        cursor += 1;
                    }
                }
                KeyEvent::Up => {
                    if !history.is_empty() {
                        match history_browse {
                            None => {
                                history_draft = input.clone();
                                history_browse = Some(0);
                                let (expr, _) = &history[history.len() - 1];
                                input = expr.clone();
                                cursor = input.len();
                                result.clear();
                                error = None;
                            }
                            Some(idx) if idx + 1 < history.len() => {
                                let new_idx = idx + 1;
                                history_browse = Some(new_idx);
                                let (expr, _) = &history[history.len() - 1 - new_idx];
                                input = expr.clone();
                                cursor = input.len();
                                result.clear();
                                error = None;
                            }
                            _ => {}
                        }
                    }
                }
                KeyEvent::Down => {
                    match history_browse {
                        None => {}
                        Some(0) => {
                            history_browse = None;
                            input = history_draft.clone();
                            history_draft.clear();
                            cursor = input.len();
                            result.clear();
                            error = None;
                        }
                        Some(idx) => {
                            let new_idx = idx - 1;
                            history_browse = Some(new_idx);
                            let (expr, _) = &history[history.len() - 1 - new_idx];
                            input = expr.clone();
                            cursor = input.len();
                            result.clear();
                            error = None;
                        }
                    }
                }
                _ => {}
            }
        } else {
            // Wait for next interrupt (yield to other tasks)
            solar_std::syscall::sys_yield();
        }
    }
}

#[no_mangle]
pub extern "C" fn solar_calc_start() -> ! {
    run_calculator();
    solar_std::syscall::sys_exit(0);
}
