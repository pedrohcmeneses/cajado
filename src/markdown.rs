//! Markdown na prévia: reconhece se o texto é markdown e, se for, desenha formatado
//! (títulos, negrito, itálico, código, listas, tarefas, citações, tabelas, separadores).

use crate::app::{FOAM, GOLD, HL_MED, IRIS, MUTED, OVERLAY, ROSE, SUBTLE, TEXT};
use eframe::egui::{self, text::LayoutJob, Color32, FontFamily, FontId, Stroke, TextFormat};

/// Quantos sinais de markdown o texto tem; a partir de 2, é tratado como markdown.
pub fn signals(s: &str) -> usize {
    let mut n = 0;
    let mut in_fence = false;
    for raw in s.lines() {
        let l = raw.trim_start();
        if l.starts_with("```") {
            in_fence = !in_fence;
            n += 2;
            continue;
        }
        if in_fence {
            continue;
        }
        if heading_level(l).is_some() {
            n += 2;
            continue;
        }
        if bullet(raw).is_some()
            || numbered(l).is_some()
            || l.starts_with("> ")
            || (l.starts_with('|') && l.trim_end().ends_with('|') && l.len() > 2)
            || is_rule(l)
        {
            n += 1;
        }
        n += pairs(l, "**") + pairs(l, "`");
        if l.contains("](") && l.contains('[') {
            n += 1;
        }
    }
    n
}

pub fn looks_markdown(s: &str) -> bool {
    signals(s) >= 2
}

fn pairs(l: &str, mark: &str) -> usize {
    l.matches(mark).count() / 2
}

fn heading_level(l: &str) -> Option<(usize, &str)> {
    let hashes = l.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&hashes) && l[hashes..].starts_with(' ') {
        Some((hashes, l[hashes..].trim()))
    } else {
        None
    }
}

fn is_rule(l: &str) -> bool {
    let t = l.trim();
    t.len() >= 3 && (t.chars().all(|c| c == '-') || t.chars().all(|c| c == '*') || t.chars().all(|c| c == '_'))
}

/// (nível de recuo, texto) de um item "- x", "* x" ou "+ x".
fn bullet(raw: &str) -> Option<(usize, &str)> {
    let indent = raw.len() - raw.trim_start().len();
    let l = raw.trim_start();
    for m in ["- ", "* ", "+ "] {
        if let Some(rest) = l.strip_prefix(m) {
            if m == "* " && rest.trim_end().ends_with('*') && !rest.contains(' ') {
                return None;
            }
            return Some((indent / 2, rest));
        }
    }
    None
}

fn numbered(l: &str) -> Option<(&str, &str)> {
    let digits = l.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 || digits > 3 {
        return None;
    }
    let rest = &l[digits..];
    rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")).map(|r| (&l[..digits], r))
}

#[derive(Clone, Copy, Default)]
struct Style {
    bold: bool,
    italic: bool,
    code: bool,
    strike: bool,
    link: bool,
}

/// Junta ao `job` uma linha com negrito, itálico, `código`, ~~riscado~~ e [links](url).
fn inline(job: &mut LayoutJob, text: &str, size: f32, color: Color32, base_bold: bool) {
    let chars: Vec<char> = text.chars().collect();
    let mut st = Style { bold: base_bold, ..Default::default() };
    let mut buf = String::new();
    let flush = |job: &mut LayoutJob, buf: &mut String, st: Style| {
        if buf.is_empty() {
            return;
        }
        let family = if st.bold { FontFamily::Name("bold".into()) } else { FontFamily::Proportional };
        let mut f = TextFormat {
            font_id: if st.code { FontId::monospace(size - 1.0) } else { FontId::new(size, family) },
            color: if st.code { ROSE } else if st.link { FOAM } else if st.bold { TEXT } else { color },
            italics: st.italic,
            ..Default::default()
        };
        if st.code {
            f.background = OVERLAY;
        }
        if st.strike {
            f.strikethrough = Stroke::new(1.0, color);
        }
        if st.link {
            f.underline = Stroke::new(1.0, FOAM.gamma_multiply(0.6));
        }
        job.append(buf, 0.0, f);
        buf.clear();
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        let prev = if i > 0 { chars[i - 1] } else { ' ' };
        if c == '`' {
            flush(job, &mut buf, st);
            st.code = !st.code;
            i += 1;
            continue;
        }
        if st.code {
            buf.push(c);
            i += 1;
            continue;
        }
        if c == '\\' && next.map(|n| "*_`[]~#\\".contains(n)).unwrap_or(false) {
            buf.push(next.unwrap());
            i += 2;
            continue;
        }
        if (c == '*' && next == Some('*')) || (c == '_' && next == Some('_') && !prev.is_alphanumeric()) {
            flush(job, &mut buf, st);
            st.bold = !st.bold;
            i += 2;
            continue;
        }
        if c == '~' && next == Some('~') {
            flush(job, &mut buf, st);
            st.strike = !st.strike;
            i += 2;
            continue;
        }
        if c == '*' || c == '_' {
            let opens = next.map(|n| !n.is_whitespace()).unwrap_or(false);
            let closes = !prev.is_whitespace();
            // `_` dentro de palavra (nome_de_arquivo) não vira itálico
            let in_word = c == '_' && prev.is_alphanumeric() && next.map(|n| n.is_alphanumeric()).unwrap_or(false);
            if !in_word && ((st.italic && closes) || (!st.italic && opens)) {
                flush(job, &mut buf, st);
                st.italic = !st.italic;
                i += 1;
                continue;
            }
        }
        if c == '[' {
            if let Some(close) = chars[i + 1..].iter().position(|x| *x == ']').map(|p| p + i + 1) {
                if chars.get(close + 1) == Some(&'(') {
                    if let Some(end) = chars[close + 2..].iter().position(|x| *x == ')').map(|p| p + close + 2) {
                        flush(job, &mut buf, st);
                        let label: String = chars[i + 1..close].iter().collect();
                        let saved = st;
                        st.link = true;
                        buf.push_str(&label);
                        flush(job, &mut buf, st);
                        st = saved;
                        i = end + 1;
                        continue;
                    }
                }
            }
        }
        buf.push(c);
        i += 1;
    }
    flush(job, &mut buf, st);
}

fn line_job(text: &str, size: f32, color: Color32, bold: bool, width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    inline(&mut job, text, size, color, bold);
    job
}

/// Desenha o texto como markdown. Linhas "── Quem ──" viram o nome de quem falou.
pub fn show(ui: &mut egui::Ui, text: &str) {
    let width = ui.available_width();
    let body = 13.0;
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    ui.spacing_mut().item_spacing.y = 3.0;
    while i < lines.len() {
        let raw = lines[i];
        let l = raw.trim_start();

        // quem falou (histórico da sessão)
        if let Some(who) = l.strip_prefix("── ").and_then(|r| r.strip_suffix(" ──")) {
            if i > 0 {
                ui.add_space(8.0);
            }
            let col = if who == crate::i18n::t("Você") { GOLD } else { IRIS };
            ui.label(egui::RichText::new(who).font(FontId::new(12.0, FontFamily::Name("bold".into()))).color(col));
            i += 1;
            continue;
        }

        // bloco de código
        if l.starts_with("```") {
            let lang = l.trim_start_matches('`').trim().to_string();
            let mut code = Vec::new();
            i += 1;
            while i < lines.len() && !lines[i].trim_start().starts_with("```") {
                code.push(lines[i]);
                i += 1;
            }
            i += 1;
            egui::Frame::NONE
                .fill(Color32::from_rgb(0x19, 0x17, 0x24))
                .stroke(Stroke::new(1.0, HL_MED))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(width - 22.0);
                    if !lang.is_empty() {
                        ui.label(egui::RichText::new(lang).size(10.5).color(MUTED));
                    }
                    ui.add(egui::Label::new(egui::RichText::new(code.join("\n")).font(FontId::monospace(11.5)).color(TEXT)).wrap());
                });
            continue;
        }

        // tabela: | a | b | seguida de |---|---|
        if l.starts_with('|') && lines.get(i + 1).map(|n| is_table_sep(n)).unwrap_or(false) {
            let mut rows: Vec<Vec<String>> = vec![cells(l)];
            i += 2;
            while i < lines.len() && lines[i].trim_start().starts_with('|') {
                rows.push(cells(lines[i].trim_start()));
                i += 1;
            }
            table(ui, &rows, width);
            continue;
        }

        if l.is_empty() {
            ui.add_space(4.0);
        } else if let Some((level, title)) = heading_level(l) {
            let size = match level {
                1 => 18.0,
                2 => 16.0,
                3 => 14.5,
                _ => 13.5,
            };
            ui.add_space(if level <= 2 { 6.0 } else { 3.0 });
            ui.add(egui::Label::new(line_job(title, size, TEXT, true, width)).wrap());
        } else if is_rule(l) {
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(2.0);
        } else if let Some(q) = l.strip_prefix('>') {
            let resp = ui
                .horizontal(|ui| {
                    ui.add_space(12.0);
                    let mut job = line_job(q.trim_start(), body, SUBTLE, false, width - 14.0);
                    for s in &mut job.sections {
                        s.format.italics = true;
                    }
                    ui.add(egui::Label::new(job).wrap());
                })
                .response;
            let r = resp.rect;
            ui.painter().rect_filled(egui::Rect::from_min_size(r.min, egui::vec2(3.0, r.height())), 1.5, IRIS.gamma_multiply(0.55));
        } else if let Some((level, rest)) = bullet(raw) {
            let (mark, rest, col) = if let Some(r) = rest.strip_prefix("[ ] ") {
                ("☐", r, SUBTLE)
            } else if let Some(r) = rest.strip_prefix("[x] ").or_else(|| rest.strip_prefix("[X] ")) {
                ("☑", r, FOAM)
            } else {
                (if level == 0 { "•" } else { "◦" }, rest, IRIS)
            };
            list_row(ui, level, mark, col, rest, width);
        } else if let Some((num, rest)) = numbered(l) {
            let level = (raw.len() - l.len()) / 2;
            list_row(ui, level, &format!("{num}."), IRIS, rest, width);
        } else {
            ui.add(egui::Label::new(line_job(raw, body, SUBTLE, false, width)).wrap());
        }
        i += 1;
    }
}

fn list_row(ui: &mut egui::Ui, level: usize, mark: &str, col: Color32, rest: &str, width: f32) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let indent = 4.0 + level as f32 * 16.0;
        ui.add_space(indent);
        let (r, _) = ui.allocate_exact_size(egui::vec2(18.0, 17.0), egui::Sense::hover());
        ui.painter().text(egui::pos2(r.min.x, r.min.y + if mark == "•" { -1.0 } else { 1.0 }), egui::Align2::LEFT_TOP, mark, FontId::proportional(if mark == "•" { 15.0 } else { 12.5 }), col);
        ui.add(egui::Label::new(line_job(rest, 13.0, SUBTLE, false, width - indent - 18.0)).wrap());
    });
}

fn is_table_sep(l: &str) -> bool {
    let t = l.trim();
    t.starts_with('|') && t.contains('-') && t.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

fn cells(l: &str) -> Vec<String> {
    let t = l.trim().trim_start_matches('|').trim_end_matches('|');
    t.split('|').map(|c| c.trim().to_string()).collect()
}

fn table(ui: &mut egui::Ui, rows: &[Vec<String>], width: f32) {
    let ncol = rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1);
    let col_w = ((width - 24.0) / ncol as f32).max(40.0);
    egui::Frame::NONE
        .stroke(Stroke::new(1.0, HL_MED))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(width - 18.0);
            egui::Grid::new(ui.next_auto_id())
                .spacing(egui::vec2(10.0, 5.0))
                .min_col_width(col_w - 10.0)
                .max_col_width(col_w - 10.0)
                .striped(true)
                .show(ui, |ui| {
                    for (ri, row) in rows.iter().enumerate() {
                        for c in 0..ncol {
                            let text = row.get(c).map(|s| s.as_str()).unwrap_or("");
                            ui.add(egui::Label::new(line_job(text, 12.5, if ri == 0 { TEXT } else { SUBTLE }, ri == 0, col_w - 10.0)).wrap());
                        }
                        ui.end_row();
                    }
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects() {
        assert!(looks_markdown("**O que mudou**\n- **Duloxetina**: 2 | 0"));
        assert!(looks_markdown("# Título\ntexto"));
        assert!(!looks_markdown("Transcrevi os 70 min já gravados."));
        assert!(!looks_markdown("nome_de_arquivo.rs e outro_nome"));
    }
}
