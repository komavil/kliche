// SPDX-License-Identifier: AGPL-3.0-or-later
//! Masquage automatique avant partage : repère dans le texte lu par l'OCR les adresses IP, adresses MAC,
//! e-mails, jetons d'accès, secrets « clé = valeur », chaînes aléatoires longues et les hôtes ou mots d'une liste,
//! puis donne les rectangles de l'image à recouvrir.
//!
//! Principes :
//! - **plutôt trop que pas assez** : un numéro de version `1.2.3.4` est pris pour une IP, un hachage pour un jeton ;
//!   l'utilisateur retire d'un clic un masque en trop, alors qu'une fuite ne se rattrape pas ;
//! - **tolérance aux erreurs de l'OCR** : `O`/`o` lus à la place de `0`, `l`/`I`/`|` à la place de `1` dans un mot
//!   fait surtout de chiffres, espace autour d'un point, virgule au lieu d'un point ;
//! - **mot entier** : un masque couvre au moins le mot lu, agrandi d'une marge ; pour un mot en partie concerné
//!   (`password=secret`), le masque part d'un caractère avant la donnée (position estimée à la proportion des
//!   caractères) et va **jusqu'à la fin du mot** : un caractère mal lu par l'OCR au milieu d'un jeton
//!   (`ghp_…VW?yZ01`) coupe la règle, mais la fin du mot reste cachée ;
//! - **clés privées** : de la ligne `-----BEGIN … PRIVATE KEY-----` à la ligne `-----END`, tout est masqué.
//!
//! Les règles sont des expressions régulières `regex-lite` (temps linéaire, pas de retour arrière exponentiel).

use std::sync::OnceLock;

use regex_lite::Regex;

use crate::image::Rect;

/// Genre d'une donnée repérée.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Genre {
    Ipv4,
    Ipv6,
    Mac,
    Email,
    Jeton,
    Secret,
    Entropie,
    Liste,
}

impl Genre {
    pub fn libelle(self) -> &'static str {
        use crate::i18n::tr;
        match self {
            Genre::Ipv4 => tr("Adresse IPv4", "IPv4 address"),
            Genre::Ipv6 => tr("Adresse IPv6", "IPv6 address"),
            Genre::Mac => tr("Adresse MAC", "MAC address"),
            Genre::Email => tr("Adresse e-mail", "E-mail address"),
            Genre::Jeton => tr("Jeton d'accès", "Access token"),
            Genre::Secret => tr("Mot de passe / secret", "Password / secret"),
            Genre::Entropie => tr("Chaîne aléatoire longue", "Long random string"),
            Genre::Liste => tr("Hôte ou mot de la liste", "Host or word from the list"),
        }
    }
}

/// Règles actives (réglages de l'utilisateur). Tout est actif par défaut.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Regles {
    pub ipv4: bool,
    pub ipv6: bool,
    pub mac: bool,
    pub email: bool,
    pub jetons: bool,
    pub secrets: bool,
    pub entropie: bool,
    /// Hôtes, domaines ou mots à masquer. `*.exemple.fr` ou `.exemple.fr` : le domaine et tous ses sous-domaines ;
    /// `srv-01` : ce nom, et le nom complet qui le prolonge (`srv-01.exemple.fr`). Casse ignorée.
    pub liste: Vec<String>,
}

impl Default for Regles {
    fn default() -> Self {
        Regles { ipv4: true, ipv6: true, mac: true, email: true, jetons: true, secrets: true, entropie: true, liste: vec![] }
    }
}

/// Donnée repérée dans un texte : octets `debut..fin` (bornes de caractères UTF-8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Trouvaille {
    pub debut: usize,
    pub fin: usize,
    pub genre: Genre,
}

fn re(cell: &'static OnceLock<Regex>, motif: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(motif).expect("motif valide"))
}

macro_rules! motif {
    ($nom:ident, $m:expr) => {
        fn $nom() -> &'static Regex {
            static C: OnceLock<Regex> = OnceLock::new();
            re(&C, $m)
        }
    };
}

motif!(re_ipv4, r"[0-9]{1,3}(?: ?[.,] ?[0-9]{1,3}){3}(?:/[0-9]{1,2})?");
motif!(re_ipv6, r"[0-9A-Fa-f]{0,4}(?::[0-9A-Fa-f]{0,4}){2,7}(?:%[0-9A-Za-z]+)?(?:/[0-9]{1,3})?");
motif!(re_mac, r"[0-9A-Fa-f]{2}(?:[:-][0-9A-Fa-f]{2}){5}|[0-9A-Fa-f]{4}\.[0-9A-Fa-f]{4}\.[0-9A-Fa-f]{4}");
// « , » ou « . » précédé d'une espace avant le domaine de premier niveau : lectures OCR courantes du point
motif!(re_email, r"[A-Za-z0-9._%+-]+ ?@ ?[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*(?:\.| ?,| \.)[A-Za-z]{2,}");
motif!(
    re_jeton,
    concat!(
        r"eyJ[A-Za-z0-9_-]{6,}\.[A-Za-z0-9_-]{6,}(?:\.[A-Za-z0-9_-]+)?",
        r"|gh[pousr]_[A-Za-z0-9]{20,}",
        r"|github_pat_[A-Za-z0-9_]{20,}",
        r"|glpat-[A-Za-z0-9_-]{16,}",
        r"|(?:AKIA|ASIA)[A-Z0-9]{16}",
        r"|xox[abprse]-[A-Za-z0-9-]{10,}",
        r"|AIza[0-9A-Za-z_-]{30,}",
        r"|[sr]k_(?:live|test)_[0-9A-Za-z]{12,}",
        r"|npm_[A-Za-z0-9]{30,}",
        r"|-----BEGIN [A-Z ]*PRIVATE KEY-----"
    )
);
// « Bearer <jeton> », « Authorization: Basic <…> » : seule la valeur est masquée (groupe 1).
motif!(re_porteur, r"(?i)(?:bearer|basic)\s+([A-Za-z0-9._~+/-]{12,}=*)");
// « mot de passe : xxx », « password=xxx », « token: xxx »… : la valeur (groupe 1) jusqu'à l'espace suivant.
motif!(
    re_secret,
    r#"(?i)(?:mot de passe|mots de passe|password|passwort|passwd|passphrase|pwd|pass|mdp|secret|client[_-]?secret|token|jeton|api[_-]?key|apikey|access[_-]?key|private[_-]?key|cl[eé] priv[eé]e|pin)["']?\s*(?:=>|[:=])\s*(?:"([^"]{1,200})"|'([^']{1,200})'|([^\s"']{1,200}))"#
);
// options de ligne de commande : « --password X », « --token=X »
motif!(re_option, r"(?i)--(?:password|passwd|pass|token|secret|api-key)[= ]+([^\s]{1,200})");
// identifiants dans une adresse : « mysql://root:Hunter2024@hote », « redis://:secret@192.0.2.5 »
motif!(re_url_mdp, r"[A-Za-z][A-Za-z0-9+.-]*://[^/\s:@]*:([^@\s/]{1,200})@");
motif!(re_entropie, r"[A-Za-z0-9+/_=-]{32,}");

/// Remplace, dans les mots faits surtout de chiffres et de points (ou deux-points), les lettres que l'OCR confond
/// avec des chiffres : `O o D` → `0`, `l I | i` → `1`. Même longueur en octets (les positions restent valables).
pub fn normaliser_ocr(texte: &str) -> String {
    let mut out = String::with_capacity(texte.len());
    for mot in texte.split_inclusive(' ') {
        // chaque suite de chiffres, séparateurs et lettres confondues est jugée seule : « (198.51.O.12) »,
        // « addr:192.0.2.l5 » sont corrigés sans toucher aux mots qui les entourent
        let b = mot.as_bytes();
        let mut i = 0;
        while i < b.len() {
            if !classe_chiffre(b[i]) {
                let n = mot[i..].chars().next().map_or(1, char::len_utf8);
                out.push_str(&mot[i..i + n]);
                i += n;
                continue;
            }
            let j = i + b[i..].iter().take_while(|c| classe_chiffre(**c)).count();
            let run = &b[i..j];
            let chiffres = run.iter().filter(|c| c.is_ascii_digit()).count();
            let seps = run.iter().filter(|c| matches!(c, b'.' | b':' | b',')).count();
            let confus = run.len() - chiffres - seps;
            if chiffres >= 3 && seps >= 1 && confus >= 1 && confus <= chiffres {
                out.extend(run.iter().map(|c| match c {
                    b'O' | b'o' | b'D' => '0',
                    b'l' | b'I' | b'|' | b'i' => '1',
                    b'S' => '5',
                    b'B' => '8',
                    c => *c as char,
                }));
            } else {
                out.push_str(&mot[i..j]);
            }
            i = j;
        }
    }
    out
}

fn classe_chiffre(c: u8) -> bool {
    c.is_ascii_digit() || matches!(c, b'.' | b':' | b',' | b'O' | b'o' | b'D' | b'l' | b'I' | b'|' | b'i' | b'S' | b'B')
}

fn bord_ok(t: &[u8], debut: usize, fin: usize, interdit: impl Fn(u8) -> bool) -> bool {
    (debut == 0 || !interdit(t[debut - 1])) && (fin >= t.len() || !interdit(t[fin]))
}

fn ipv4_valide(s: &str) -> bool {
    let s = s.split('/').next().unwrap_or("");
    let octets: Vec<&str> = s.split(['.', ',']).map(str::trim).collect();
    octets.len() == 4 && octets.iter().all(|o| !o.is_empty() && o.len() <= 3 && o.parse::<u16>().is_ok_and(|v| v <= 255))
}

fn ipv6_valide(s: &str) -> bool {
    let s = s.split(['/', '%']).next().unwrap_or("");
    s.matches(':').count() >= 2 && s.parse::<std::net::Ipv6Addr>().is_ok()
}

/// La chaîne ressemble-t-elle à un secret tiré au hasard (au moins trois classes de caractères parmi minuscules,
/// majuscules, chiffres, symboles ; ou hexadécimal de 32 caractères et plus avec lettres et chiffres) ?
fn aleatoire(s: &str) -> bool {
    let b = s.as_bytes();
    let min = b.iter().any(u8::is_ascii_lowercase);
    let maj = b.iter().any(u8::is_ascii_uppercase);
    let chi = b.iter().any(u8::is_ascii_digit);
    let sym = b.iter().any(|c| matches!(c, b'+' | b'/' | b'_' | b'=' | b'-'));
    let hex = b.iter().all(u8::is_ascii_hexdigit) && chi && (min || maj);
    // un mot composé (« les-reglages-de-mon-application-preferee ») n'est pas aléatoire
    let morceaux_longs = s.split(['-', '_', '/']).filter(|m| m.len() >= 3).count();
    let compose = morceaux_longs >= 3 && !chi;
    !compose && (hex || [min, maj, chi, sym].iter().filter(|x| **x).count() >= 3)
}

/// Trouve toutes les données sensibles d'un texte (une ligne lue par l'OCR, ou un texte quelconque).
/// Résultat trié, chevauchements fusionnés (le genre retenu est celui de la première trouvaille).
pub fn detecter(texte: &str, regles: &Regles) -> Vec<Trouvaille> {
    let norm = normaliser_ocr(texte);
    let t = norm.as_bytes();
    let mut v: Vec<Trouvaille> = Vec::new();
    let mut push = |debut: usize, fin: usize, genre: Genre| {
        if fin > debut {
            v.push(Trouvaille { debut, fin, genre });
        }
    };
    if regles.ipv4 {
        for m in re_ipv4().find_iter(&norm) {
            let bord = bord_ok(t, m.start(), m.end(), |c| c.is_ascii_digit());
            if bord && ipv4_valide(m.as_str()) {
                push(m.start(), m.end(), Genre::Ipv4);
            }
        }
    }
    if regles.mac {
        for m in re_mac().find_iter(&norm) {
            if bord_ok(t, m.start(), m.end(), |c| c.is_ascii_hexdigit() || c == b':') {
                push(m.start(), m.end(), Genre::Mac);
            }
        }
    }
    if regles.ipv6 {
        for m in re_ipv6().find_iter(&norm) {
            if bord_ok(t, m.start(), m.end(), |c| c.is_ascii_hexdigit()) && ipv6_valide(m.as_str()) {
                push(m.start(), m.end(), Genre::Ipv6);
            }
        }
    }
    if regles.email {
        for m in re_email().find_iter(texte) {
            push(m.start(), m.end(), Genre::Email);
        }
    }
    if regles.jetons {
        for m in re_jeton().find_iter(texte) {
            push(m.start(), m.end(), Genre::Jeton);
        }
        for c in re_porteur().captures_iter(texte) {
            if let Some(g) = c.get(1) {
                push(g.start(), g.end(), Genre::Jeton);
            }
        }
    }
    if regles.secrets {
        for c in re_secret().captures_iter(texte) {
            if let Some(g) = c.get(1).or_else(|| c.get(2)).or_else(|| c.get(3)) {
                push(g.start(), g.end(), Genre::Secret);
            }
        }
        for re in [re_option(), re_url_mdp()] {
            for c in re.captures_iter(texte) {
                if let Some(g) = c.get(1) {
                    push(g.start(), g.end(), Genre::Secret);
                }
            }
        }
    }
    if regles.entropie {
        for m in re_entropie().find_iter(texte) {
            if aleatoire(m.as_str()) {
                push(m.start(), m.end(), Genre::Entropie);
            }
        }
    }
    for (debut, fin) in chercher_liste(texte, &regles.liste) {
        push(debut, fin, Genre::Liste);
    }
    fusionner(v)
}

fn fusionner(mut v: Vec<Trouvaille>) -> Vec<Trouvaille> {
    v.sort_by_key(|t| (t.debut, std::cmp::Reverse(t.fin)));
    let mut out: Vec<Trouvaille> = Vec::with_capacity(v.len());
    for t in v {
        match out.last_mut() {
            Some(d) if t.debut <= d.fin => d.fin = d.fin.max(t.fin),
            _ => out.push(t),
        }
    }
    out
}

fn car_nom(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'-' || c == b'_'
}

/// Entrées de la liste trouvées dans le texte (casse ignorée), étendues au nom complet qui les prolonge
/// (`srv-01` → `srv-01.exemple.fr`) et, pour un domaine (`*.exemple.fr`), aux sous-domaines qui le précèdent.
fn chercher_liste(texte: &str, liste: &[String]) -> Vec<(usize, usize)> {
    let bas = minuscules_meme_longueur(texte);
    let t = bas.as_bytes();
    let mut out = vec![];
    for entree in liste {
        let e = minuscules_meme_longueur(entree.trim());
        let (domaine, e) = match e.strip_prefix("*.").or_else(|| e.strip_prefix('.')) {
            Some(d) => (true, d.to_string()),
            None => (false, e),
        };
        if e.len() < 2 {
            continue;
        }
        let mut depart = 0;
        while let Some(i) = bas[depart..].find(&e) {
            let (mut debut, mut fin) = (depart + i, depart + i + e.len());
            // caractère suivant entier (une entrée peut commencer par « É »)
            depart = debut + bas[debut..].chars().next().map_or(1, char::len_utf8);
            // à gauche, « - » ne bloque pas : « prod-srv-dc01 » contient l'entrée « srv-dc01 »
            if debut > 0 && (t[debut - 1].is_ascii_alphanumeric() || t[debut - 1] == b'_') {
                continue;
            }
            if domaine {
                // sous-domaines à gauche : a.b.exemple.fr
                while debut > 0 && (car_nom(t[debut - 1]) || t[debut - 1] == b'.') {
                    debut -= 1;
                }
                while t[debut] == b'.' {
                    debut += 1;
                }
            }
            if fin < t.len() && car_nom(t[fin]) {
                continue;
            }
            // nom complet à droite : .exemple.fr
            while fin + 1 < t.len() && t[fin] == b'.' && car_nom(t[fin + 1]) {
                fin += 1;
                while fin < t.len() && car_nom(t[fin]) {
                    fin += 1;
                }
            }
            out.push((debut, fin));
        }
    }
    out
}

/// Minuscules Unicode (« NÉVERS » → « névers »), caractère par caractère quand la minuscule a la même longueur en
/// octets : les positions trouvées restent valables dans le texte d'origine.
fn minuscules_meme_longueur(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let mut m = c.to_lowercase();
        match (m.next(), m.next()) {
            (Some(l), None) if l.len_utf8() == c.len_utf8() => out.push(l),
            _ => out.push(c),
        }
    }
    out
}

// ------------------------------------------------------------------ texte de l'OCR -> image ---

/// Un mot lu par l'OCR et son rectangle dans l'image.
#[derive(Debug, Clone, PartialEq)]
pub struct MotOcr {
    pub texte: String,
    pub rect: Rect,
}

/// Une ligne lue par l'OCR (mots de gauche à droite).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LigneOcr {
    pub mots: Vec<MotOcr>,
}

impl LigneOcr {
    /// Texte de la ligne (mots séparés d'une espace) et position de chaque mot dans ce texte.
    pub fn texte(&self) -> (String, Vec<(usize, usize)>) {
        let mut s = String::new();
        let mut pos = Vec::with_capacity(self.mots.len());
        for (i, m) in self.mots.iter().enumerate() {
            if i > 0 {
                s.push(' ');
            }
            let d = s.len();
            s.push_str(&m.texte);
            pos.push((d, s.len()));
        }
        (s, pos)
    }

    pub fn rect(&self) -> Rect {
        self.mots.iter().fold(Rect::default(), |r, m| r.union(&m.rect))
    }
}

/// Zone à masquer : rectangle de l'image, genre, et texte trouvé (montré dans la liste des masques, jamais
/// enregistré dans l'historique).
#[derive(Debug, Clone, PartialEq)]
pub struct Zone {
    pub rect: Rect,
    pub genre: Genre,
    pub texte: String,
}

/// Rectangles à recouvrir pour des lignes lues par l'OCR. `marge` : pixels ajoutés autour de chaque masque.
pub fn zones_a_masquer(lignes: &[LigneOcr], regles: &Regles, marge: u32) -> Vec<Zone> {
    let mut out = vec![];
    let mut dans_cle = false;
    for l in lignes {
        let (texte, pos) = l.texte();
        if dans_cle {
            out.push(Zone { rect: l.rect().grow(marge), genre: Genre::Jeton, texte: texte.clone() });
            if texte.contains("-----END") || texte.contains("PRIVATE KEY-----") && texte.contains("END") {
                dans_cle = false;
            }
            continue;
        }
        if regles.jetons && texte.contains("PRIVATE KEY-----") && texte.contains("BEGIN") {
            dans_cle = !texte.contains("-----END");
        }
        for tr in detecter(&texte, regles) {
            let mut rect = Rect::default();
            for (i, &(d, f)) in pos.iter().enumerate() {
                if f <= tr.debut || d >= tr.fin {
                    continue;
                }
                rect = rect.union(&partie_du_mot(&l.mots[i], d, tr.debut));
            }
            if !rect.is_empty() {
                out.push(Zone { rect: rect.grow(marge), genre: tr.genre, texte: texte[tr.debut..tr.fin].to_string() });
            }
        }
    }
    out
}

/// Partie d'un mot (`d..f` dans le texte de la ligne) à couvrir pour `debut..fin` : de trois caractères avant la
/// donnée (position estimée à la proportion des caractères : marge pour une police proportionnelle) jusqu'à la
/// fin du mot.
fn partie_du_mot(m: &MotOcr, d: usize, debut: usize) -> Rect {
    if debut <= d {
        return m.rect;
    }
    let texte = &m.texte;
    let n = texte.chars().count().max(1) as f64;
    let avant = texte[..(debut - d).min(texte.len())].chars().count() as f64;
    let a = (avant - 3.0).max(0.0);
    let x0 = m.rect.x + (m.rect.w as f64 * a / n).floor() as i32;
    let x1 = m.rect.right() as i32;
    Rect::new(x0, m.rect.y, (x1 - x0).max(1) as u32, m.rect.h)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn genres(t: &str) -> Vec<(Genre, String)> {
        detecter(t, &Regles::default()).into_iter().map(|x| (x.genre, t[x.debut..x.fin].to_string())).collect()
    }

    fn un(t: &str) -> (Genre, String) {
        let g = genres(t);
        assert_eq!(g.len(), 1, "{t:?} -> {g:?}");
        g[0].clone()
    }

    #[test]
    fn ipv4() {
        assert_eq!(un("ping 198.51.100.254 ok"), (Genre::Ipv4, "198.51.100.254".into()));
        assert_eq!(un("réseau 192.0.2.0/24"), (Genre::Ipv4, "192.0.2.0/24".into()));
        assert_eq!(un("(8.8.8.8)"), (Genre::Ipv4, "8.8.8.8".into()));
        // octet hors plage, trop de chiffres autour
        assert!(genres("999.1.1.1").is_empty());
        assert!(genres("1234.1.1.1").is_empty());
        assert!(genres("rien ici 3.14").is_empty());
    }

    #[test]
    fn ipv4_erreurs_ocr() {
        assert_eq!(un("198.51.O.l2").0, Genre::Ipv4);
        assert_eq!(un("adresse 192.0.2.1O").0, Genre::Ipv4);
        assert_eq!(un("198.51. 0.12 reste").1, "198.51. 0.12");
        assert_eq!(un("192,168,1,1").0, Genre::Ipv4);
        // un mot ordinaire n'est pas touché par la normalisation
        assert_eq!(normaliser_ocr("Olivier lit 1.0"), "Olivier lit 1.0");
        assert_eq!(normaliser_ocr("203.O.l.2 x"), "203.0.1.2 x");
        assert_eq!(normaliser_ocr("203.O.l.2 x").len(), "203.0.1.2 x".len());
    }

    #[test]
    fn ipv6_et_mac() {
        assert_eq!(un("fe80::1%eth0 lien").0, Genre::Ipv6);
        assert_eq!(un("2001:db8:85a3::8a2e:370:7334").0, Genre::Ipv6);
        assert_eq!(un("2001:db8::/32").1, "2001:db8::/32");
        assert!(genres("il est 12:30:45").is_empty());
        assert_eq!(un("eth0 00:08:9b:c5:7b:35 up"), (Genre::Mac, "00:08:9b:c5:7b:35".into()));
        assert_eq!(un("MAC 00-1A-2B-3C-4D-5E").0, Genre::Mac);
        assert_eq!(un("cisco 0011.2233.4455").0, Genre::Mac);
    }

    #[test]
    fn emails() {
        assert_eq!(un("écrire à jean.dupont+tickets@exemple.fr merci"), (Genre::Email, "jean.dupont+tickets@exemple.fr".into()));
        assert_eq!(un("admin @ exemple.com").0, Genre::Email);
        assert!(genres("pas@domaine").is_empty());
    }

    #[test]
    fn jetons() {
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
        assert_eq!(un(&format!("jeton {jwt}")).0, Genre::Jeton);
        assert_eq!(un("ghp_aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789").0, Genre::Jeton);
        assert_eq!(un("glpat-AbCdEfGhIjKlMnOpQrSt").0, Genre::Jeton);
        // clé temporaire STS (ASIA…), même règle que les clés longues AKIA…
        assert_eq!(un("clé ASIAZZZZTESTKLICHE01").0, Genre::Jeton);
        assert_eq!(un("xoxb-123456789012-abcdefghij").0, Genre::Jeton);
        // PKCS#8 (« BEGIN PRIVATE KEY ») et clé chiffrée : la règle couvre tous les en-têtes « … PRIVATE KEY »
        assert_eq!(un("-----BEGIN PRIVATE KEY-----").0, Genre::Jeton);
        assert_eq!(un("-----BEGIN ENCRYPTED PRIVATE KEY-----").0, Genre::Jeton);
        assert_eq!(un("Authorization: Bearer abcdef0123456789xyz"), (Genre::Jeton, "abcdef0123456789xyz".into()));
    }

    #[test]
    fn secrets_cle_valeur() {
        assert_eq!(un("password=hunter2"), (Genre::Secret, "hunter2".into()));
        assert_eq!(un("Mot de passe : Azerty!23 fin"), (Genre::Secret, "Azerty!23".into()));
        assert_eq!(un("MDP: s3cr3t"), (Genre::Secret, "s3cr3t".into()));
        assert_eq!(un(r#""api_key": "k-123""#), (Genre::Secret, "k-123".into()));
        assert!(genres("le mot de passe est oublié").is_empty());
    }

    #[test]
    fn entropie() {
        assert_eq!(un("secret Zx8Qp2Lm9Vt4Rw7Ks1Jd6Hf3Gn5Bc0Ya").0, Genre::Entropie);
        assert_eq!(un("sha 3a7bd3e2360a3d29eea436fcfb7e44c735d117c42d1c1835420b6b9942dd4f1b").0, Genre::Entropie);
        assert!(genres("les-reglages-de-mon-application-preferee").is_empty());
        assert!(genres("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa").is_empty());
    }

    #[test]
    fn liste_hotes_et_domaines() {
        let r = Regles { liste: vec!["srv-dc01".into(), "*.exemple.lan".into(), "Projet X".into()], ..Regles::default() };
        let d = |t: &str| detecter(t, &r).into_iter().map(|x| t[x.debut..x.fin].to_string()).collect::<Vec<_>>();
        assert_eq!(d("connexion à SRV-DC01 ok"), vec!["SRV-DC01"]);
        assert_eq!(d("srv-dc01.exemple.lan répond"), vec!["srv-dc01.exemple.lan"]);
        assert_eq!(d("web.app.exemple.lan et exemple.lan"), vec!["web.app.exemple.lan", "exemple.lan"]);
        assert!(d("srv-dc012 autre").is_empty());
        assert!(d("xsrv-dc01").is_empty());
        assert!(d("pasexemple.lan").is_empty());
        assert_eq!(d("le projet x avance"), vec!["projet x"]);
    }

    #[test]
    fn regles_desactivees() {
        let r = Regles { ipv4: false, email: false, ..Regles::default() };
        assert!(detecter("1.2.3.4 a@b.fr", &r).is_empty());
    }

    #[test]
    fn fusion_des_chevauchements() {
        // une IP dans une valeur de secret : un seul masque
        let v = detecter("password=192.0.2.1x", &Regles::default());
        assert_eq!(v.len(), 1);
    }

    fn mot(t: &str, x: i32, w: u32) -> MotOcr {
        MotOcr { texte: t.into(), rect: Rect::new(x, 10, w, 20) }
    }

    #[test]
    fn zones_sur_les_mots() {
        let l = LigneOcr { mots: vec![mot("serveur", 0, 70), mot("198.51.", 80, 80), mot("0.12", 165, 40), mot("ok", 210, 20)] };
        let z = zones_a_masquer(&[l], &Regles::default(), 2);
        assert_eq!(z.len(), 1);
        assert_eq!(z[0].genre, Genre::Ipv4);
        assert_eq!(z[0].rect, Rect::new(78, 8, 129, 24));
    }

    #[test]
    fn zone_partielle_jusqu_a_la_fin_du_mot() {
        // jeton mal lu (« ? » au milieu) : la règle s'arrête au « ? », le masque va jusqu'au bout du mot
        let l = LigneOcr { mots: vec![mot("jeton", 0, 50), mot("ghp_aBcDeFgHiJkLmNoPqRsTuVW?yZ0123", 60, 340)] };
        let z = zones_a_masquer(&[l], &Regles::default(), 0);
        assert_eq!(z.len(), 1);
        assert_eq!(z[0].genre, Genre::Jeton);
        assert_eq!(z[0].rect.right(), 400);
    }

    #[test]
    fn zone_partielle_d_un_mot() {
        // « password=hunter2 » (16 caractères, 160 px) : la valeur (7 car.) + 3 caractères de marge à gauche
        let l = LigneOcr { mots: vec![mot("password=hunter2", 0, 160)] };
        let z = zones_a_masquer(&[l], &Regles::default(), 0);
        assert_eq!(z.len(), 1);
        assert_eq!(z[0].rect, Rect::new(60, 10, 100, 20));
        assert_eq!(z[0].texte, "hunter2");
    }

    #[test]
    fn cle_privee_sur_plusieurs_lignes() {
        let l = |t: &str, y: i32| LigneOcr { mots: vec![MotOcr { texte: t.into(), rect: Rect::new(0, y, 300, 10) }] };
        let lignes = [
            l("avant", 0),
            l("-----BEGIN PRIVATE KEY-----", 10),
            l("MIIEowIBAAKCAQEA7x", 20),
            l("lignecourte", 30),
            l("-----END PRIVATE KEY-----", 40),
            l("après", 50),
        ];
        let z = zones_a_masquer(&lignes, &Regles::default(), 0);
        let ys: Vec<i32> = z.iter().map(|z| z.rect.y).collect();
        assert_eq!(ys, vec![10, 20, 30, 40]);
    }

    #[test]
    fn liste_accentuee_sans_panique() {
        let r = Regles { liste: vec!["École".into(), "Névers".into(), "srv-dc01".into(), ".ß".into()], ..Regles::default() };
        let t = "École de NÉVERS, hôte prod-srv-dc01 et straße .ß";
        let v: Vec<&str> = detecter(t, &r).iter().map(|x| &t[x.debut..x.fin]).collect();
        assert!(v.contains(&"École"), "{v:?}");
        assert!(v.contains(&"NÉVERS"), "{v:?}");
        assert!(v.contains(&"srv-dc01"), "{v:?}");
    }

    #[test]
    fn detecter_ne_panique_jamais() {
        let r = Regles { liste: vec!["é".into(), "Ørsted".into(), "e\u{301}x".into(), "*.ß.fr".into()], ..Regles::default() };
        let morceaux = ["é", "Ø", "ß", "e\u{301}", "10.0.", "O", "l", "@", ":", "=", "\"", "'", " ", "-", ".", "srv", "ghp_", "://"];
        let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
        for _ in 0..20_000 {
            let mut t = String::new();
            for _ in 0..12 {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                t.push_str(morceaux[(x % morceaux.len() as u64) as usize]);
            }
            for tr in detecter(&t, &r) {
                assert!(t.is_char_boundary(tr.debut) && t.is_char_boundary(tr.fin), "{t:?}");
            }
        }
    }

    #[test]
    fn contournements_releves_par_la_revue() {
        let cas = [
            ("(198.51.O.12)", "198.51.O.12"),
            ("addr:192.0.2.l5", "192.0.2.l5"),
            ("172.16.S.20", "172.16.S.20"),
            ("jean.dupont@exemple,fr", "jean.dupont@exemple,fr"),
            ("'password' => 'Hunter2024'", "Hunter2024"),
            ("password: \"mon secret\"", "mon secret"),
            ("--password Azerty123", "Azerty123"),
            ("Passwort: Geheim99", "Geheim99"),
            ("PIN: 4821", "4821"),
            ("mysql://root:Hunter2024@db", "Hunter2024"),
            ("redis://:Sup3rS3cret@192.0.2.5", "Sup3rS3cret"),
        ];
        for (t, attendu) in cas {
            let v: Vec<&str> = detecter(t, &Regles::default()).iter().map(|x| &t[x.debut..x.fin]).collect();
            assert!(v.iter().any(|m| m.contains(attendu)), "{t} → {v:?}");
        }
        // pas de faux positif sur un texte ordinaire
        assert!(detecter("Version 2.1 du 12 mars, page 3 sur 10.", &Regles::default()).is_empty());
    }
}
