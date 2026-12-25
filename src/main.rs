//! Cajado, o launcher do Herdr: abre, você busca, escolhe e ele fecha.
//! (o cajado é o que o pastor usa para conduzir o rebanho; herder = pastor)
//!
//! Uso:
//!   cajado                              abre com o estado real do Herdr; se já estiver aberto,
//!                                       fecha (o mesmo atalho abre e fecha)
//!   cajado --demo                       abre com dados de exemplo (nada é executado)
//!   cajado --screenshot f.png           desenha ~120 quadros com dados de exemplo, salva a
//!                                       imagem da janela e sai (sem pegar o foco)

mod app;
mod config;
mod exec;
mod i18n;
mod i18n_en;
mod items;
mod markdown;
mod model;
mod orca;
mod search;
mod single;
mod titulo;

use eframe::egui;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    i18n::set(&config::get().language);
    let mut shot_path: Option<PathBuf> = None;
    let mut demo = false;
    let mut preset = app::Preset::default();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--screenshot" => {
                shot_path = args.get(i + 1).map(PathBuf::from);
                i += 1;
            }
            "--demo" => demo = true,
            "--query" => {
                preset.query = args.get(i + 1).cloned();
                i += 1;
            }
            "--filtro" => {
                let f = args.get(i + 1).map(|x| search::fold(x)).unwrap_or_default();
                preset.scope = items::Scope::ALL.iter().copied().find(|s| s.id() == f || search::fold(s.label()) == f);
                i += 1;
            }
            "--acoes" => preset.actions = true,
            "--previa" => preset.preview = true,
            "--ajustes" => preset.settings = true,
            "--form" => {
                preset.form = args.get(i + 1).cloned();
                i += 1;
            }
            "--check" => {
                check();
                return Ok(());
            }
            // Testes de ponta a ponta: o mesmo caminho da janela (itens reais + exec), sem janela.
            "--rodar" => {
                let alvo = args.get(i + 1).cloned().unwrap_or_default();
                let rotulo = args.get(i + 2).cloned().unwrap_or_default();
                let texto = args.get(i + 3).cloned().unwrap_or_default();
                let sem_foco = args.iter().any(|a| a == "--sem-foco");
                std::process::exit(rodar(&alvo, &rotulo, &texto, sem_foco));
            }
            // Processo de fundo que dá à tab nova um título pelo assunto (ver titulo.rs).
            "--titular" => {
                let tab = args.get(i + 1).cloned().unwrap_or_default();
                let task = args.get(i + 2).cloned().unwrap_or_default();
                std::process::exit(titulo::run(&tab, &task));
            }
            // Processo de fundo que acorda uma hibernada e manda a mensagem (ver exec.rs).
            "--acordar-e-mandar" => {
                let session = args.get(i + 1).cloned().unwrap_or_default();
                std::process::exit(exec::wake_and_send_process(&session));
            }
            "--ler" => {
                let alvo = args.get(i + 1).cloned().unwrap_or_default();
                std::process::exit(ler(&alvo));
            }
            // As conversas que a janela mostraria para este texto, uma por linha. Com
            // `--busca <texto>`, `--rodar` e `--ler` também aceitam a sessão de uma delas.
            "--conversas" => {
                let texto = args.get(i + 1).cloned().unwrap_or_default();
                std::process::exit(conversas(&texto));
            }
            "-h" | "--help" => {
                println!("{}", i18n::t("cajado [--demo] [--screenshot arquivo.png] [--query texto] [--filtro nome] [--acoes] [--previa] [--ajustes] [--check]"));
                return Ok(());
            }
            _ => {}
        }
        i += 1;
    }

    let shooting = shot_path.is_some();
    // Uma janela só: chamar de novo com ela aberta fecha (o atalho abre e fecha).
    let _guard = if shooting || demo { None } else {
        match single::claim() {
            Some(g) => Some(g),
            None => return Ok(()),
        }
    };
    // A foto nunca usa o estado real (nomes de tabs e sessões ficam fora da imagem).
    let demo = demo || shooting;

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Cajado")
        .with_app_id("cajado")
        .with_inner_size([780.0, 520.0])
        .with_min_inner_size([560.0, 360.0])
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false);
    if shooting {
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    } else {
        viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnTop).with_active(true);
    }

    let mut options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    if shooting {
        options.run_and_return = true;
        #[cfg(target_os = "macos")]
        {
            options.event_loop_builder = Some(Box::new(|b| {
                use winit::platform::macos::EventLoopBuilderExtMacOS;
                b.with_activate_ignoring_other_apps(false);
            }));
        }
    }

    let shot = shot_path.map(|path| {
        if let Some(dir) = path.parent() {
            if !dir.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(dir);
            }
        }
        app::Shot { path, frames: 0, requested: false, done: Arc::new(AtomicBool::new(false)), error: Arc::new(Mutex::new(None)) }
    });

    eframe::run_native(
        "cajado",
        options,
        Box::new(move |cc| Ok(Box::new(app::LauncherApp::new(cc, demo, shot, preset)))),
    )
}

/// Lê o Herdr real e mostra só contagens (sem nomes), para conferir sem abrir janela.
fn check() {
    let t = std::time::Instant::now();
    let snap = model::load_live();
    let ms = t.elapsed().as_millis();
    let built = items::build(&snap);
    let count = |k: items::Kind| built.iter().filter(|i| i.kind == k).count();
    println!("{}", tr!("leitura em {} ms", ms));
    println!("{}", tr!("spaces {} · tabs {} · terminais {} · hibernadas {} · recentes {} · comandos {}",
        count(items::Kind::Space), count(items::Kind::Tab), count(items::Kind::Agent),
        count(items::Kind::Hibernated), count(items::Kind::Recent), count(items::Kind::Command)));
    let cards = model::card_existence();
    println!("{}", tr!("cards conferidos: {}", cards.map(|m| tr!("{} ({} existem)", m.len(), m.values().filter(|v| **v).count())).unwrap_or(i18n::t("não").into())));
    println!("{}", tr!("configuração: {}{}", config::path().display(), if config::path().exists() { "" } else { i18n::t(" (não existe; padrões)") }));
    let hib_with_place = snap.hibernated.iter().filter(|h| h.space_name.is_some()).count();
    println!("{}", tr!("hibernadas com space conhecido: {}", hib_with_place));
    let claude = snap.terminals.iter().filter(|t| t.is_claude()).count();
    println!("{}", tr!("terminais com Claude: {} · sem pane: {}", claude, snap.terminals.iter().filter(|t| !t.has_pane()).count()));
    for p in &snap.problems {
        println!("{}", tr!("problema: {}", p));
    }
    if let Some(t) = snap.terminals.iter().find(|t| t.is_claude()) {
        match exec::read_terminal(&t.id) {
            Ok(txt) => println!("{}", tr!("prévia ao vivo de um Claude: {} linhas", txt.lines().count())),
            Err(e) => println!("{}", tr!("prévia ao vivo falhou: {}", e)),
        }
    }
    if let Some(h) = snap.hibernated.first() {
        match exec::read_transcript(&h.session) {
            Ok(txt) => println!("{}", tr!("prévia de hibernada: {} mensagens · markdown: {}", txt.matches("── ").count() / 2, if markdown::looks_markdown(&txt) { i18n::t("sim") } else { i18n::t("não") })),
            Err(e) => println!("{}", tr!("prévia de hibernada falhou: {}", e)),
        }
    }
    if orca::installed() {
        println!("{}", match orca::indexed() {
            Ok(n) => tr!("conversas no índice do Orca: {}", n),
            Err(e) => e,
        });
    }
    println!("{}", tr!("Claude novo abre em: {}", items::claude_space(&snap).map(|s| s.name.as_str()).unwrap_or(i18n::t("(space da tela)"))));
    let w = search::words("hibern");
    println!("{}", tr!("busca 'hibern' acha {} itens", built.iter().filter(|i| search::score(&w, &i.title, &i.subtitle, &i.keywords) > 0).count()));
}

/// Acha o item real cujo alvo (terminal, sessão, id de space ou tab) bate.
fn achar_item(alvo: &str) -> Option<items::Item> {
    let snap = model::load_live();
    let items = items::build(&snap);
    if let Some(sp) = items.iter().find(|it| it.kind == items::Kind::Space && it.title == alvo) {
        return Some(sp.clone());
    }
    let args: Vec<String> = std::env::args().collect();
    if let Some(texto) = args.iter().position(|a| a == "--busca").and_then(|i| args.get(i + 1)) {
        let hits = orca::search(texto).map_err(|e| eprintln!("{e}")).ok()?;
        let hit = hits.iter().find(|h| h.session == alvo)?;
        return Some(items::conversation(hit, &items, &snap, &config::get(), orca::now()));
    }
    items.into_iter().find(|it| match &it.preview {
        items::Preview::Terminal { id } => id == alvo,
        items::Preview::Hibernated { session } => session == alvo,
        items::Preview::Conversation(_) => false,
        items::Preview::Text(_) => it.kind == items::Kind::Space && it.title == alvo,
    })
}

/// `--conversas <texto>`: sessão, etiqueta, título, pasta e o que o Enter faz.
fn conversas(texto: &str) -> i32 {
    let snap = model::load_live();
    let items = items::build(&snap);
    match orca::search(texto) {
        Ok(hits) => {
            for h in &hits {
                let it = items::conversation(h, &items, &snap, &config::get(), orca::now());
                let label = it.accessory.as_ref().map(|a| a.0.as_str()).unwrap_or("");
                println!("{}\t{label}\t{}\t{}\t{}", h.session, it.title, it.subtitle, it.actions[0].label);
            }
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// `--rodar <alvo> "<início do rótulo>" [texto] [--sem-foco]`: roda a ação do item como a janela.
fn rodar(alvo: &str, rotulo: &str, texto: &str, sem_foco: bool) -> i32 {
    let Some(it) = achar_item(alvo) else {
        eprintln!("{}", tr!("item não encontrado: {}", alvo));
        return 2;
    };
    let Some(def) = it.actions.iter().find(|a| a.label.starts_with(rotulo)) else {
        eprintln!("{}", tr!("ação não encontrada em “{}”; há: {}", it.title, it.actions.iter().map(|a| a.label.as_str()).collect::<Vec<_>>().join(" | ")));
        return 2;
    };
    let mut action = def.action.clone();
    if matches!(action, items::Action::Compose) {
        let Some((reply, ..)) = items::reply(&it.preview, texto) else {
            eprintln!("{}", tr!("não dá para mandar mensagem a “{}”", it.title));
            return 1;
        };
        action = reply;
    }
    // Formulário: o texto preenche o primeiro campo obrigatório vazio (como se digitado).
    if let items::Action::Form { cmd, fields, .. } = &action {
        let mut fields = fields.clone();
        if let Some(f) = fields.iter_mut().find(|f| f.required && f.value.trim().is_empty()) {
            f.value = texto.to_string();
        }
        match exec::form_args(&fields) {
            Ok(args) => action = items::Action::Do { cmd: cmd.clone(), args },
            Err(e) => {
                eprintln!("{e}");
                return 1;
            }
        }
    }
    if sem_foco {
        if let items::Action::Do { args, .. } = &mut action {
            if let Some(o) = args.as_object_mut() {
                o.insert("focus".into(), serde_json::Value::Bool(false));
            }
        }
    }
    match exec::run(&action) {
        Ok(m) => {
            println!("{m}");
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// `--ler <alvo>`: o texto que a prévia (Espaço) mostraria.
fn ler(alvo: &str) -> i32 {
    let Some(it) = achar_item(alvo) else {
        eprintln!("{}", tr!("item não encontrado: {}", alvo));
        return 2;
    };
    let r = match &it.preview {
        items::Preview::Terminal { id } => exec::read_terminal(id),
        items::Preview::Hibernated { session } => exec::read_transcript(session),
        items::Preview::Conversation(c) => exec::read_conversation(c),
        items::Preview::Text(t) => Ok(t.clone()),
    };
    match r {
        Ok(t) => {
            println!("{t}");
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}
