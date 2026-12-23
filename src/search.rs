//! Busca tolerante: ignora acentos e maiúsculas, aceita pedaços de palavras e letras salteadas
//! ("acd hib" acha "Acordar hibernada").

pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let base = match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            'ñ' | 'Ñ' => 'n',
            _ => c,
        };
        for l in base.to_lowercase() {
            out.push(l);
        }
    }
    out
}

/// Pontua um texto (já dobrado) contra uma palavra da busca (já dobrada). 0 = não casa.
fn word_score(hay: &str, needle: &str, fuzzy: bool) -> i32 {
    if needle.is_empty() {
        return 1;
    }
    if hay == needle {
        return 120;
    }
    if hay.starts_with(needle) {
        return 100;
    }
    // começo de palavra
    let mut best = 0;
    for (i, _) in hay.match_indices(needle) {
        let prev = hay[..i].chars().last();
        let at_word = prev.map(|p| !p.is_alphanumeric()).unwrap_or(true);
        best = best.max(if at_word { 80 } else { 55 });
    }
    if best > 0 || !fuzzy {
        return best;
    }
    // letras na ordem, salteadas
    let mut it = hay.chars();
    let mut gaps = 0;
    for nc in needle.chars() {
        let mut found = false;
        for hc in it.by_ref() {
            if hc == nc {
                found = true;
                break;
            }
            gaps += 1;
        }
        if !found {
            return 0;
        }
    }
    (35 - gaps.min(30)).max(5)
}

/// Pontua um item: título pesa mais, depois subtítulo e palavras-chave.
/// Toda palavra da busca precisa casar em algum campo.
pub fn score(query_words: &[String], title: &str, subtitle: &str, keywords: &str) -> i32 {
    score_with(query_words, title, subtitle, keywords, true)
}

/// O mesmo; `scattered` diz se letras salteadas no título também valem.
pub fn score_with(query_words: &[String], title: &str, subtitle: &str, keywords: &str, scattered: bool) -> i32 {
    if query_words.is_empty() {
        return 1;
    }
    let t = fold(title);
    let s = fold(subtitle);
    let k = fold(keywords);
    let mut total = 0;
    for w in query_words {
        let st = word_score(&t, w, scattered) * 3;
        let ss = word_score(&s, w, false) * 2;
        let sk = word_score(&k, w, false) * 2;
        let best = st.max(ss).max(sk);
        if best == 0 {
            return 0;
        }
        total += best;
    }
    total
}

pub fn words(query: &str) -> Vec<String> {
    fold(query).split_whitespace().map(|w| w.to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn acentos_e_salteadas() {
        assert!(score(&words("hibernacao"), "Sessão hibernação", "", "") > 0);
        assert!(score(&words("acd"), "Acordar", "", "") > 0);
        assert_eq!(score(&words("xyz"), "Acordar", "", ""), 0);
        assert!(score(&words("acor"), "Acordar", "", "") > score(&words("acor"), "Tabacor", "", ""));
    }
}
