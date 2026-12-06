//! Preferências de cada pessoa, em `~/.config/cajado/config.json` (ou `$CAJADO_CONFIG`).
//! Sem o arquivo, valem os padrões abaixo. Exemplo comentado: `config.exemplo.json`.

use serde::Deserialize;
use std::path::PathBuf;
use std::sync::OnceLock;

#[derive(Deserialize, Debug)]
#[serde(default)]
pub struct Config {
    /// Space onde um Claude novo abre (nome ou pasta que contenha esta palavra).
    /// Vazio: o space que está na tela.
    pub default_space: String,
    /// Dar à tab nova com tarefa um título pelo assunto, perguntado a uma IA.
    pub auto_title: bool,
    /// Modelo do Claude que escreve esse título.
    pub title_model: String,
}

impl Default for Config {
    fn default() -> Self {
        Config { default_space: String::new(), auto_title: true, title_model: "haiku".into() }
    }
}

pub fn path() -> PathBuf {
    if let Some(p) = std::env::var_os("CAJADO_CONFIG") {
        return PathBuf::from(p);
    }
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| crate::model::home().join(".config"));
    base.join("cajado").join("config.json")
}

/// A configuração lida uma vez (arquivo com erro: avisa e usa os padrões).
pub fn get() -> &'static Config {
    static CFG: OnceLock<Config> = OnceLock::new();
    CFG.get_or_init(|| match std::fs::read_to_string(path()) {
        Ok(s) => serde_json::from_str(&s).unwrap_or_else(|e| {
            eprintln!("cajado: {} com erro ({e}); usando os padrões", path().display());
            Config::default()
        }),
        Err(_) => Config::default(),
    })
}
