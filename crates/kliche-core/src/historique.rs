// SPDX-License-Identifier: AGPL-3.0-or-later
//! Historique des captures : un index `historique.jsonl` (une entrée JSON par ligne) dans le dossier des données,
//! avec recherche par texte (texte lu par l'OCR, titre de la fenêtre, nom du fichier), par date et par source.
//!
//! Choix : un fichier texte plutôt qu'une base SQLite (+1,5 Mo de binaire) : quelques milliers d'entrées se
//! lisent en quelques millisecondes. L'index ne contient **jamais** le texte d'une donnée masquée : le texte OCR
//! enregistré est celui de l'image finale, où les zones masquées sont remplacées par `▇▇▇`.
//! Une ligne illisible est ignorée (et conservée telle quelle à la réécriture), jamais bloquante.

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::nommage::Source;

/// Texte OCR gardé par capture (caractères).
pub const MAX_TEXTE_OCR: usize = 20_000;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Entree {
    /// Identifiant unique (horodatage en millisecondes + compteur).
    pub id: String,
    /// Chemin du fichier image.
    pub fichier: PathBuf,
    /// Date locale `AAAA-MM-JJTHH:MM:SS`.
    pub date: String,
    pub source: Source,
    /// Titre de la fenêtre capturée (mode fenêtre), sinon vide.
    #[serde(default)]
    pub fenetre: String,
    pub largeur: u32,
    pub hauteur: u32,
    /// Texte lu dans l'image finale (zones masquées remplacées).
    #[serde(default)]
    pub texte: String,
    /// Nombre de zones masquées.
    #[serde(default)]
    pub masques: u32,
}

/// Minuscules sans accents (é → e, ç → c…), pour une recherche tolérante.
pub fn plier(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' | 'ã' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' | 'ì' => 'i',
            'ô' | 'ö' | 'ó' | 'ò' | 'õ' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            'ÿ' => 'y',
            c => c,
        })
        .collect()
}

/// Requête : mots (tous présents, casse et accents ignorés), filtres `source:zone|fenetre|ecran|import` (mots
/// anglais acceptés : `area`, `window`, `screen`) et
/// `date:AAAA-MM-JJ` (ou un début : `date:2026-12`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Requete {
    pub mots: Vec<String>,
    pub source: Option<Source>,
    pub date: Option<String>,
}

impl Requete {
    pub fn lire(q: &str) -> Requete {
        let mut r = Requete::default();
        for m in q.split_whitespace() {
            let p = plier(m);
            if let Some(s) = p.strip_prefix("source:") {
                r.source = match s {
                    "zone" | "area" => Some(Source::Zone),
                    "fenetre" | "window" => Some(Source::Fenetre),
                    "ecran" | "screen" => Some(Source::Ecran),
                    "import" => Some(Source::Import),
                    _ => r.source,
                };
            } else if let Some(d) = p.strip_prefix("date:") {
                if !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
                    r.date = Some(d.to_string());
                }
            } else {
                r.mots.push(p);
            }
        }
        r
    }

    pub fn accepte(&self, e: &Entree) -> bool {
        if self.source.is_some_and(|s| s != e.source) {
            return false;
        }
        if self.date.as_ref().is_some_and(|d| !e.date.starts_with(d.as_str())) {
            return false;
        }
        if self.mots.is_empty() {
            return true;
        }
        let nom = e.fichier.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let foin = plier(&format!("{} {} {} {}", e.texte, e.fenetre, nom, e.date));
        self.mots.iter().all(|m| foin.contains(m.as_str()))
    }
}

/// Historique ouvert sur un fichier d'index.
/// Taille lue au plus dans `historique.jsonl`.
const MAX_INDEX: u64 = 64 * 1024 * 1024;

pub struct Historique {
    chemin: PathBuf,
}

impl Historique {
    pub fn ouvrir(dossier_donnees: &Path) -> Historique {
        Historique { chemin: dossier_donnees.join("historique.jsonl") }
    }

    pub fn chemin(&self) -> &Path {
        &self.chemin
    }

    /// Ajoute une entrée (texte borné, sans retour à la ligne possible : JSON sur une ligne).
    pub fn ajouter(&self, mut e: Entree) -> std::io::Result<()> {
        e.texte = e.texte.chars().take(MAX_TEXTE_OCR).collect();
        e.fenetre = e.fenetre.chars().filter(|c| !c.is_control()).take(300).collect();
        if let Some(p) = self.chemin.parent() {
            crate::creer_dossier_prive(p)?;
        }
        let mut ligne = serde_json::to_string(&e).map_err(std::io::Error::other)?;
        ligne.push('\n');
        let mut o = std::fs::OpenOptions::new();
        o.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut f = o.open(&self.chemin)?;
        f.write_all(ligne.as_bytes())
    }

    fn lignes(&self) -> Vec<String> {
        // octets lus puis convertis ligne par ligne : un octet invalide (UTF-8) n'abîme que sa ligne
        {
            // 64 Mio au plus (des centaines de milliers d'entrées) : un fichier démesuré ne bloque pas l'appli
            use std::io::Read;
            let mut b = Vec::new();
            let _ = std::fs::File::open(&self.chemin).and_then(|f| f.take(MAX_INDEX).read_to_end(&mut b));
            String::from_utf8_lossy(&b).lines().map(String::from).collect()
        }
    }

    /// Toutes les entrées lisibles, la plus récente d'abord.
    pub fn toutes(&self) -> Vec<Entree> {
        let mut v: Vec<Entree> = self.lignes().iter().filter_map(|l| serde_json::from_str(l).ok()).collect();
        v.reverse();
        v
    }

    /// Recherche (voir [`Requete`]), la plus récente d'abord, au plus `max` résultats.
    pub fn chercher(&self, q: &str, max: usize) -> Vec<Entree> {
        let r = Requete::lire(q);
        self.toutes().into_iter().filter(|e| r.accepte(e)).take(max).collect()
    }

    /// Réécrit l'index en gardant les lignes pour lesquelles `garder` répond vrai (les lignes illisibles restent).
    fn reecrire(&self, mut garder: impl FnMut(&Entree) -> bool) -> std::io::Result<Vec<Entree>> {
        let mut retirees = vec![];
        let mut out = String::new();
        for l in self.lignes() {
            match serde_json::from_str::<Entree>(&l) {
                Ok(e) if !garder(&e) => retirees.push(e),
                _ => {
                    out.push_str(&l);
                    out.push('\n');
                }
            }
        }
        if !retirees.is_empty() {
            crate::ecrire_atomique(&self.chemin, out.as_bytes())?;
        }
        Ok(retirees)
    }

    /// Retire une entrée de l'index et, si `fichier` est vrai, supprime son image (seulement si elle est dans
    /// `dossier_captures` : jamais un fichier hors du dossier des captures, même si l'index a été modifié).
    pub fn retirer(&self, id: &str, fichier: bool, dossier_captures: &Path) -> std::io::Result<bool> {
        let r = self.reecrire(|e| e.id != id)?;
        if fichier {
            for e in &r {
                supprimer_si_dans(&e.fichier, dossier_captures);
            }
        }
        Ok(!r.is_empty())
    }

    /// Rétention : retire les entrées plus anciennes que `avant` (date `AAAA-MM-JJ…`), images comprises (même
    /// garde-fou de dossier). Renvoie le nombre d'entrées retirées.
    pub fn purger_avant(&self, avant: &str, dossier_captures: &Path) -> std::io::Result<usize> {
        let r = self.reecrire(|e| e.date.as_str() >= avant)?;
        for e in &r {
            supprimer_si_dans(&e.fichier, dossier_captures);
        }
        Ok(r.len())
    }
}

/// Supprime `f` seulement si son chemin réel est sous `dossier` (liens et `..` résolus).
fn supprimer_si_dans(f: &Path, dossier: &Path) -> bool {
    let (Ok(fr), Ok(dr)) = (std::fs::canonicalize(f), std::fs::canonicalize(dossier)) else { return false };
    fr.starts_with(&dr) && fr.is_file() && std::fs::remove_file(&fr).is_ok()
}

/// Nouvel identifiant d'entrée.
pub fn nouvel_id() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    format!("{ms}-{}", N.fetch_add(1, Ordering::Relaxed))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(id: &str, dossier: &Path, date: &str, source: Source, texte: &str, fenetre: &str) -> Entree {
        Entree {
            id: id.into(),
            fichier: dossier.join(format!("{id}.png")),
            date: date.into(),
            source,
            fenetre: fenetre.into(),
            largeur: 10,
            hauteur: 10,
            texte: texte.into(),
            masques: 0,
        }
    }

    #[test]
    fn requetes() {
        let r = Requete::lire("Erreur  source:fenetre date:2026-12");
        assert_eq!(r.mots, vec!["erreur"]);
        assert_eq!(r.source, Some(Source::Fenetre));
        assert_eq!(r.date.as_deref(), Some("2026-12"));
        assert_eq!(Requete::lire("date:../x").date, None);
        assert_eq!(plier("Élément Ça"), "element ca");
    }

    #[test]
    fn sources_en_anglais() {
        // L'aide anglaise propose `source:area|window|screen` : chaque mot doit filtrer comme son équivalent.
        for (fr, en, s) in [("zone", "area", Source::Zone), ("fenetre", "window", Source::Fenetre), ("ecran", "screen", Source::Ecran)] {
            assert_eq!(Requete::lire(&format!("source:{fr}")).source, Some(s));
            assert_eq!(Requete::lire(&format!("source:{en}")).source, Some(s));
            assert_eq!(Requete::lire(&format!("Source:{}", en.to_uppercase())).source, Some(s));
        }
        let d = tempfile::tempdir().unwrap();
        let h = Historique::ouvrir(d.path());
        h.ajouter(e("1", d.path(), "2026-12-27T10:00:00", Source::Zone, "", "")).unwrap();
        h.ajouter(e("2", d.path(), "2026-12-28T09:00:00", Source::Fenetre, "", "")).unwrap();
        let ids = |q: &str| h.chercher(q, 10).iter().map(|e| e.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids("source:area"), vec!["1"]);
        assert_eq!(ids("source:area"), ids("source:zone"));
    }

    #[test]
    fn ajout_recherche_ordre() {
        let d = tempfile::tempdir().unwrap();
        let h = Historique::ouvrir(d.path());
        h.ajouter(e("1", d.path(), "2026-12-27T10:00:00", Source::Zone, "Accès refusé au partage", "")).unwrap();
        h.ajouter(e("2", d.path(), "2026-12-28T09:00:00", Source::Fenetre, "Connexion établie", "Terminal")).unwrap();
        h.ajouter(e("3", d.path(), "2026-12-28T11:00:00", Source::Ecran, "", "")).unwrap();
        assert_eq!(h.toutes().iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), vec!["3", "2", "1"]);
        assert_eq!(h.chercher("acces refuse", 10)[0].id, "1");
        assert_eq!(h.chercher("terminal", 10)[0].id, "2");
        assert_eq!(h.chercher("date:2026-12-28", 10).len(), 2);
        assert_eq!(h.chercher("source:ecran", 10)[0].id, "3");
        assert_eq!(h.chercher("3.png", 10)[0].id, "3");
        assert!(h.chercher("absent", 10).is_empty());
        assert_eq!(h.chercher("", 2).len(), 2);
    }

    #[test]
    fn lignes_illisibles_ignorees_et_gardees() {
        let d = tempfile::tempdir().unwrap();
        let h = Historique::ouvrir(d.path());
        h.ajouter(e("1", d.path(), "2026-12-27T10:00:00", Source::Zone, "a", "")).unwrap();
        std::fs::OpenOptions::new().append(true).open(h.chemin()).unwrap().write_all(b"{casse\n").unwrap();
        h.ajouter(e("2", d.path(), "2026-12-28T10:00:00", Source::Zone, "b", "")).unwrap();
        assert_eq!(h.toutes().len(), 2);
        assert!(h.retirer("1", false, d.path()).unwrap());
        let brut = std::fs::read_to_string(h.chemin()).unwrap();
        assert!(brut.contains("{casse"));
        assert_eq!(h.toutes().len(), 1);
    }

    #[test]
    fn octets_invalides_n_abiment_que_leur_ligne() {
        let d = tempfile::tempdir().unwrap();
        let h = Historique::ouvrir(d.path());
        h.ajouter(e("1", d.path(), "2026-12-27T10:00:00", Source::Zone, "a", "")).unwrap();
        std::fs::OpenOptions::new().append(true).open(h.chemin()).unwrap().write_all(b"\xff\xfe{\n").unwrap();
        h.ajouter(e("2", d.path(), "2026-12-28T10:00:00", Source::Zone, "b", "")).unwrap();
        assert_eq!(h.toutes().len(), 2);
    }

    #[test]
    fn retrait_et_purge_bornes_au_dossier() {
        let d = tempfile::tempdir().unwrap();
        let ailleurs = tempfile::tempdir().unwrap();
        let h = Historique::ouvrir(d.path());
        let a = e("a", d.path(), "2026-01-01T00:00:00", Source::Zone, "", "");
        let mut b = e("b", d.path(), "2026-01-02T00:00:00", Source::Zone, "", "");
        b.fichier = ailleurs.path().join("b.png");
        let c = e("c", d.path(), "2026-12-01T00:00:00", Source::Zone, "", "");
        for x in [&a, &b, &c] {
            std::fs::write(&x.fichier, b"png").unwrap();
            h.ajouter(x.clone()).unwrap();
        }
        assert_eq!(h.purger_avant("2026-06-01", d.path()).unwrap(), 2);
        assert!(!a.fichier.exists(), "image du dossier supprimée");
        assert!(b.fichier.exists(), "image hors du dossier jamais supprimée");
        assert!(c.fichier.exists());
        assert!(h.retirer("c", true, d.path()).unwrap());
        assert!(!c.fichier.exists());
        assert!(!h.retirer("c", true, d.path()).unwrap());
    }

    #[test]
    fn texte_borne() {
        let d = tempfile::tempdir().unwrap();
        let h = Historique::ouvrir(d.path());
        h.ajouter(e("1", d.path(), "2026-12-27T10:00:00", Source::Zone, &"x".repeat(50_000), "a\nb")).unwrap();
        let t = &h.toutes()[0];
        assert_eq!(t.texte.len(), MAX_TEXTE_OCR);
        assert_eq!(t.fenetre, "ab");
        assert_ne!(nouvel_id(), nouvel_id());
    }
}
