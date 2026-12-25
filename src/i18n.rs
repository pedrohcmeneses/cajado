//! Idiomas da interface: inglês (o idioma oficial) e português do Brasil.
//!
//! O código escreve cada texto em português dentro de `t("…")` (ou `tr!("… {} …", valor)` quando
//! há valores no meio); a tabela em `i18n_en.rs` guarda a versão em inglês. Em português o texto
//! sai como está; em inglês sai a tradução. Texto sem tradução cai no português (o teste
//! `todo_texto_tem_traducao` acusa antes de chegar lá).
//!
//! Escolha do idioma (`language` no config.json): "auto" (padrão), "en" ou "pt". Automático =
//! português quando o sistema está em português, senão inglês:
//!   - macOS: primeiro idioma de `defaults read -g AppleLanguages`;
//!   - Linux e demais: `LC_ALL`, `LC_MESSAGES` ou `LANG` (o primeiro que estiver preenchido).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Pt,
}

/// Opções da tela de configurações: (valor gravado, rótulo). Os nomes dos idiomas não se traduzem.
pub const CHOICES: [(&str, &str); 3] = [("auto", ""), ("en", "English"), ("pt", "Português (Brasil)")];

static PT: AtomicBool = AtomicBool::new(false);

pub fn lang() -> Lang {
    if PT.load(Ordering::Relaxed) {
        Lang::Pt
    } else {
        Lang::En
    }
}

/// Aplica o valor de `language` do config.json (e o usa dali em diante).
pub fn set(choice: &str) {
    // CAJADO_LANG=en|pt vale por cima do config (testes e capturas de tela).
    let env = std::env::var("CAJADO_LANG").ok().filter(|v| !v.trim().is_empty());
    let choice = env.as_deref().unwrap_or(choice);
    PT.store(resolve(choice, &system_lang()) == Lang::Pt, Ordering::Relaxed);
}

/// O idioma que vale para uma escolha ("auto", "en", "pt") dado o idioma do sistema.
pub fn resolve(choice: &str, system: &Lang) -> Lang {
    match choice {
        "pt" | "pt-BR" | "pt_BR" => Lang::Pt,
        "en" => Lang::En,
        _ => *system,
    }
}

/// O idioma que o Automático escolhe neste sistema.
pub fn system_lang() -> Lang {
    if cfg!(target_os = "macos") {
        if let Some(l) = mac_languages().as_deref().and_then(first_apple_language) {
            return from_tag(&l);
        }
    }
    from_env(|k| std::env::var(k).ok())
}

/// "pt-BR", "pt_BR.UTF-8", "pt" → português; qualquer outra coisa (ou nada) → inglês.
pub fn from_tag(tag: &str) -> Lang {
    let t = tag.trim().to_ascii_lowercase();
    if t == "pt" || t.starts_with("pt-") || t.starts_with("pt_") || t.starts_with("pt.") || t.starts_with("pt@") {
        Lang::Pt
    } else {
        Lang::En
    }
}

/// Linux: a primeira variável preenchida entre LC_ALL, LC_MESSAGES e LANG decide.
pub fn from_env(get: impl Fn(&str) -> Option<String>) -> Lang {
    for k in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Some(v) = get(k).filter(|v| !v.trim().is_empty()) {
            return from_tag(&v);
        }
    }
    Lang::En
}

/// A saída de `defaults read -g AppleLanguages` é uma lista: `(\n    "pt-BR",\n    "en-BR"\n)`.
pub fn first_apple_language(text: &str) -> Option<String> {
    let start = text.find('"').map(|i| i + 1).or_else(|| {
        // sem aspas: `(\n    pt-BR,\n ...)`
        text.find(|c: char| c.is_ascii_alphabetic())
    })?;
    let rest = &text[start..];
    let end = rest.find(|c: char| c == '"' || c == ',' || c.is_whitespace() || c == ')').unwrap_or(rest.len());
    let tag = &rest[..end];
    (!tag.is_empty()).then(|| tag.to_string())
}

fn mac_languages() -> Option<String> {
    let out = std::process::Command::new("/usr/bin/defaults").args(["read", "-g", "AppleLanguages"]).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).to_string())
}

fn table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| crate::i18n_en::EN.iter().copied().collect())
}

/// O texto na língua escolhida. A chave é o texto em português.
pub fn t(pt: &'static str) -> &'static str {
    if lang() == Lang::Pt {
        pt
    } else {
        table().get(pt).copied().unwrap_or(pt)
    }
}

/// Troca cada `{}` do modelo, em ordem, pelos valores (e `{0}`, `{1}`… pela posição).
pub fn fmt(template: &str, args: &[String]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut next = 0;
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        if let Some(end) = rest.find('}') {
            let name = &rest[1..end];
            let idx = if name.is_empty() {
                next += 1;
                Some(next - 1)
            } else {
                name.parse::<usize>().ok()
            };
            match idx.and_then(|n| args.get(n)) {
                Some(v) => out.push_str(v),
                None => out.push_str(&rest[..=end]),
            }
            rest = &rest[end + 1..];
        } else {
            break;
        }
    }
    out.push_str(rest);
    out
}

/// `tr!("{} tabs · {}", a, b)`: como `format!`, mas com o modelo traduzido.
#[macro_export]
macro_rules! tr {
    ($tpl:literal $(, $arg:expr)* $(,)?) => {
        $crate::i18n::fmt($crate::i18n::t($tpl), &[$(($arg).to_string()),*])
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| pairs.iter().find(|p| p.0 == k).map(|p| p.1.to_string())
    }

    #[test]
    fn linux_segue_lc_all_depois_lc_messages_depois_lang() {
        assert_eq!(from_env(env(&[("LANG", "pt_BR.UTF-8")])), Lang::Pt);
        assert_eq!(from_env(env(&[("LANG", "en_US.UTF-8")])), Lang::En);
        assert_eq!(from_env(env(&[("LC_ALL", "en_US.UTF-8"), ("LANG", "pt_BR.UTF-8")])), Lang::En);
        assert_eq!(from_env(env(&[("LC_MESSAGES", "pt_PT.UTF-8"), ("LANG", "en_US.UTF-8")])), Lang::Pt);
        assert_eq!(from_env(env(&[("LC_ALL", ""), ("LANG", "pt_BR")])), Lang::Pt);
        assert_eq!(from_env(env(&[("LANG", "C.UTF-8")])), Lang::En);
        assert_eq!(from_env(env(&[])), Lang::En);
    }

    #[test]
    fn mac_usa_o_primeiro_idioma_preferido() {
        let pt = "(\n    \"pt-BR\",\n    \"en-BR\"\n)\n";
        let en = "(\n    \"en-US\",\n    \"pt-BR\"\n)\n";
        assert_eq!(from_tag(&first_apple_language(pt).unwrap()), Lang::Pt);
        assert_eq!(from_tag(&first_apple_language(en).unwrap()), Lang::En);
        assert_eq!(first_apple_language("(\n    pt\n)").as_deref(), Some("pt"));
        assert_eq!(first_apple_language(""), None);
    }

    #[test]
    fn escolha_manual_vence_o_sistema() {
        assert_eq!(resolve("auto", &Lang::Pt), Lang::Pt);
        assert_eq!(resolve("auto", &Lang::En), Lang::En);
        assert_eq!(resolve("en", &Lang::Pt), Lang::En);
        assert_eq!(resolve("pt", &Lang::En), Lang::Pt);
        assert_eq!(resolve("qualquer coisa", &Lang::En), Lang::En);
    }

    #[test]
    fn fmt_troca_na_ordem_e_por_posicao() {
        let a = vec!["1".to_string(), "dois".to_string()];
        assert_eq!(fmt("{} e {}", &a), "1 e dois");
        assert_eq!(fmt("{1} antes de {0}", &a), "dois antes de 1");
        assert_eq!(fmt("sem valores", &a), "sem valores");
    }

    /// Todo texto escrito em `t("…")`/`tr!("…")` tem tradução, e a tabela não tem entrada sobrando.
    #[test]
    fn todo_texto_tem_traducao() {
        let table = table();
        let mut usados = std::collections::HashSet::new();
        let mut faltam: Vec<String> = vec![];
        for (nome, src) in [
            ("app.rs", include_str!("app.rs")),
            ("config.rs", include_str!("config.rs")),
            ("exec.rs", include_str!("exec.rs")),
            ("items.rs", include_str!("items.rs")),
            ("main.rs", include_str!("main.rs")),
            ("markdown.rs", include_str!("markdown.rs")),
            ("model.rs", include_str!("model.rs")),
            ("orca.rs", include_str!("orca.rs")),
            ("titulo.rs", include_str!("titulo.rs")),
        ] {
            for lit in literais(src) {
                if !table.contains_key(lit.as_str()) && !faltam.contains(&lit) {
                    faltam.push(lit.clone());
                    eprintln!("sem tradução em {nome}: {lit:?}");
                }
                usados.insert(lit);
            }
        }
        assert!(faltam.is_empty(), "{} textos sem tradução", faltam.len());
        // Textos que chegam a `t()` por variável, não por literal (os modos do Claude, em config.rs).
        const POR_VARIAVEL: [&str; 7] = [
            "sem pedir permissões",
            "aceita edições",
            "aceita edições sozinho",
            "plano",
            "em modo plano",
            "pede permissões",
            "pedindo permissões",
        ];
        for (pt, _) in crate::i18n_en::EN {
            assert!(usados.contains(*pt) || POR_VARIAVEL.contains(pt), "entrada da tabela sem uso: {pt:?}");
        }
    }

    /// Literais passados a `t(` ou `tr!(` (com ou sem `crate::i18n::` na frente).
    fn literais(src: &str) -> Vec<String> {
        let mut out = vec![];
        let b: Vec<char> = src.chars().collect();
        let mut i = 0;
        while i < b.len() {
            let ahead: String = b[i..(i + 6).min(b.len())].iter().collect();
            let antes_ok = i == 0 || !(b[i - 1].is_alphanumeric() || b[i - 1] == '_');
            let abre = if antes_ok && ahead.starts_with("tr!(\"") {
                5
            } else if antes_ok && ahead.starts_with("t(\"") {
                3
            } else {
                0
            };
            if abre > 0 {
                let mut j = i + abre;
                let mut lit = String::new();
                while j < b.len() && b[j] != '"' {
                    if b[j] == '\\' {
                        j += 1;
                        match b.get(j) {
                            Some('n') => lit.push('\n'),
                            Some('"') => lit.push('"'),
                            Some('\\') => lit.push('\\'),
                            Some('\n') => {
                                // continuação de linha: some a quebra e o recuo
                                while b.get(j + 1).map(|c| c.is_whitespace()).unwrap_or(false) {
                                    j += 1;
                                }
                            }
                            Some(c) => {
                                lit.push('\\');
                                lit.push(*c);
                            }
                            None => {}
                        }
                    } else {
                        lit.push(b[j]);
                    }
                    j += 1;
                }
                out.push(lit);
                i = j;
            }
            i += 1;
        }
        out
    }
}
