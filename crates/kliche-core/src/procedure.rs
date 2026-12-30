// SPDX-License-Identifier: AGPL-3.0-or-later
//! Mode procédure : chaque capture ajoute une étape numérotée (image + légende) à un document, exporté en
//! Markdown (fichier `.md` + dossier d'images) ou en HTML autonome (images incluses, un seul fichier à envoyer).
//!
//! Sécurité de l'export : titre et légendes échappés (HTML et Markdown), images incluses en `data:` PNG,
//! page HTML avec une politique de contenu stricte (`default-src 'none'`) : aucun script, aucune ressource externe.

use std::path::{Path, PathBuf};

use base64::Engine;

use crate::i18n::Lang;

pub const MAX_LEGENDE: usize = 2_000;
pub const MAX_TITRE: usize = 200;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Etape {
    /// Image finale de l'étape (PNG annoté et masqué).
    pub image: PathBuf,
    #[serde(default)]
    pub legende: String,
}

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Procedure {
    pub titre: String,
    /// Date de création `AAAA-MM-JJ`.
    #[serde(default)]
    pub date: String,
    pub etapes: Vec<Etape>,
}

fn borne(s: &str, n: usize, lignes: bool) -> String {
    s.chars().filter(|c| !c.is_control() || lignes && *c == '\n').take(n).collect()
}

impl Procedure {
    pub fn nouvelle(titre: &str, date: &str) -> Procedure {
        Procedure { titre: borne(titre, MAX_TITRE, false), date: borne(date, 10, false), etapes: vec![] }
    }

    /// Ajoute une étape et renvoie son numéro (à partir de 1).
    pub fn ajouter(&mut self, image: PathBuf, legende: &str) -> usize {
        self.etapes.push(Etape { image, legende: borne(legende, MAX_LEGENDE, true) });
        self.etapes.len()
    }

    pub fn legende(&mut self, i: usize, legende: &str) {
        if let Some(e) = self.etapes.get_mut(i) {
            e.legende = borne(legende, MAX_LEGENDE, true);
        }
    }

    pub fn retirer(&mut self, i: usize) -> Option<Etape> {
        (i < self.etapes.len()).then(|| self.etapes.remove(i))
    }

    /// Déplace l'étape `de` à la place `vers` (les numéros suivent l'ordre).
    pub fn deplacer(&mut self, de: usize, vers: usize) {
        if de < self.etapes.len() && vers < self.etapes.len() {
            let e = self.etapes.remove(de);
            self.etapes.insert(vers, e);
        }
    }

    pub fn charger(chemin: &Path) -> Option<Procedure> {
        let p: Procedure = serde_json::from_slice(&std::fs::read(chemin).ok()?).ok()?;
        let mut q = Procedure::nouvelle(&p.titre, &p.date);
        for e in p.etapes {
            q.ajouter(e.image, &e.legende);
        }
        Some(q)
    }

    pub fn enregistrer(&self, chemin: &Path) -> std::io::Result<()> {
        if let Some(d) = chemin.parent() {
            crate::creer_dossier_prive(d)?;
        }
        crate::ecrire_atomique(chemin, &serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?)
    }

    fn titre_ou_defaut(&self, lang: Lang) -> String {
        if self.titre.trim().is_empty() {
            (if lang == Lang::En { "Procedure" } else { "Procédure" }).to_string()
        } else {
            self.titre.clone()
        }
    }

    /// Exporte en Markdown : `<dossier>/<nom>.md` et les images dans `<dossier>/<nom>-images/etape-NN.png`.
    /// Renvoie le chemin du `.md`. Un export existant du même nom est remplacé.
    pub fn exporter_markdown(&self, dossier: &Path, nom: &str, lang: Lang) -> Result<PathBuf, String> {
        let nom = crate::nommage::nettoyer(nom);
        let rep_img = format!("{nom}-images");
        std::fs::create_dir_all(dossier.join(&rep_img)).map_err(|e| e.to_string())?;
        let etape = if lang == Lang::En { "Step" } else { "Étape" };
        let mut md = format!("# {}\n\n", echapper_md(&self.titre_ou_defaut(lang)));
        if !self.date.is_empty() {
            md.push_str(&format!("_{}_\n\n", echapper_md(&self.date)));
        }
        for (i, e) in self.etapes.iter().enumerate() {
            let n = i + 1;
            let fichier = format!("etape-{n:02}.png");
            let png = lire_png_etape(&e.image)?;
            crate::ecrire_atomique(&dossier.join(&rep_img).join(&fichier), &png).map_err(|err| format!("{fichier} : {err}"))?;
            md.push_str(&format!("## {etape} {n}\n\n"));
            if !e.legende.trim().is_empty() {
                for l in e.legende.lines() {
                    md.push_str(&echapper_md(l));
                    md.push_str("  \n");
                }
                md.push('\n');
            }
            md.push_str(&format!("![{etape} {n}]({rep_img}/{fichier})\n\n"));
        }
        let p = dossier.join(format!("{nom}.md"));
        crate::ecrire_atomique(&p, md.as_bytes()).map_err(|e| e.to_string())?;
        Ok(p)
    }

    /// Page HTML autonome (thème clair / sombre suivant le système du lecteur, images incluses).
    pub fn html(&self, lang: Lang) -> Result<String, String> {
        let (etape, pied) = if lang == Lang::En { ("Step", "Made with kliche") } else { ("Étape", "Réalisé avec kliche") };
        let titre = echapper_html(&self.titre_ou_defaut(lang));
        let mut h = String::new();
        h.push_str(&format!(
            "<!DOCTYPE html>\n<html lang=\"{}\">\n<head>\n<meta charset=\"utf-8\">\n\
             <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data:; style-src 'unsafe-inline'\">\n\
             <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{titre}</title>\n<style>\n{CSS}</style>\n</head>\n<body>\n<main>\n<h1>{titre}</h1>\n",
            if lang == Lang::En { "en" } else { "fr" }
        ));
        if !self.date.is_empty() {
            h.push_str(&format!("<p class=\"date\">{}</p>\n", echapper_html(&self.date)));
        }
        for (i, e) in self.etapes.iter().enumerate() {
            let n = i + 1;
            let png = lire_png_etape(&e.image)?;
            let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
            h.push_str(&format!("<section>\n<h2><span class=\"n\">{n}</span> {etape} {n}</h2>\n"));
            if !e.legende.trim().is_empty() {
                let l: Vec<String> = e.legende.lines().map(echapper_html).collect();
                h.push_str(&format!("<p>{}</p>\n", l.join("<br>")));
            }
            h.push_str(&format!("<img src=\"data:image/png;base64,{b64}\" alt=\"{etape} {n}\">\n</section>\n"));
        }
        h.push_str(&format!("<footer>{pied}</footer>\n</main>\n</body>\n</html>\n"));
        Ok(h)
    }

    pub fn exporter_html(&self, chemin: &Path, lang: Lang) -> Result<(), String> {
        let h = self.html(lang)?;
        crate::ecrire_atomique(chemin, h.as_bytes()).map_err(|e| e.to_string())
    }
}

/// Taille maximale d'une image d'étape lue pour l'export.
pub const MAX_IMAGE_ETAPE: u64 = 256 * 1024 * 1024;

/// Lit l'image d'une étape **avant** de l'exporter : fichier ordinaire non vide d'au plus 256 Mio, signature
/// PNG complète en tête, image décodable. Un chemin modifié dans `procedure-en-cours.json` (`/etc/passwd`,
/// `/proc/self/environ`, `/dev/zero`) n'est ni lu en entier ni recopié dans l'export.
pub fn lire_png_etape(chemin: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let err = |m: &str| format!("{} : {m}", chemin.display());
    let md = std::fs::metadata(chemin).map_err(|e| err(&e.to_string()))?;
    if !md.is_file() || md.len() == 0 || md.len() > MAX_IMAGE_ETAPE {
        return Err(err("pas une image PNG de kliche"));
    }
    let mut f = std::fs::File::open(chemin).map_err(|e| err(&e.to_string()))?;
    let mut png = Vec::with_capacity(md.len() as usize);
    f.by_ref().take(MAX_IMAGE_ETAPE + 1).read_to_end(&mut png).map_err(|e| err(&e.to_string()))?;
    if png.len() as u64 > MAX_IMAGE_ETAPE || !png.starts_with(b"\x89PNG\r\n\x1a\n") || crate::image::Rgba::from_png(&png).is_err() {
        return Err(err("pas une image PNG de kliche"));
    }
    Ok(png)
}

const CSS: &str = "\
:root{color-scheme:light dark;--fond:#ffffff;--texte:#13202a;--doux:#44525c;--carte:#f4f6f8;--accent:#6f4fd8}\n\
@media (prefers-color-scheme:dark){:root{--fond:#0f1418;--texte:#eef3f6;--doux:#c2ccd3;--carte:#1b2a32;--accent:#a48cf5}}\n\
body{margin:0;background:var(--fond);color:var(--texte);font:16px/1.5 system-ui,sans-serif}\n\
main{max-width:1100px;margin:0 auto;padding:24px}\n\
h1{font-size:28px;margin:0 0 4px}.date{color:var(--doux);margin:0 0 24px}\n\
section{background:var(--carte);border-radius:8px;padding:16px 20px;margin:0 0 20px}\n\
h2{font-size:20px;margin:0 0 8px;display:flex;align-items:center;gap:10px}\n\
.n{display:inline-flex;align-items:center;justify-content:center;width:30px;height:30px;border-radius:50%;background:var(--accent);color:#fff;font-size:16px}\n\
img{max-width:100%;height:auto;border:1px solid var(--doux);border-radius:4px}\n\
footer{color:var(--doux);font-size:13px;margin-top:24px}\n";

/// Échappe le HTML (contenu et attributs).
pub fn echapper_html(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            c => o.push(c),
        }
    }
    o
}

/// Échappe les caractères qui ont un sens en Markdown (et le HTML brut que beaucoup de lecteurs Markdown
/// interprètent), pour qu'une légende reste du texte.
pub fn echapper_md(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' | '`' | '*' | '_' | '{' | '}' | '[' | ']' | '(' | ')' | '#' | '+' | '!' | '|' | '~' | '>' | '-' => {
                o.push('\\');
                o.push(c);
            }
            '<' => o.push_str("&lt;"),
            '&' => o.push_str("&amp;"),
            c => o.push(c),
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::Rgba;

    fn img(d: &Path, n: &str) -> PathBuf {
        let p = d.join(n);
        std::fs::write(&p, Rgba::new(2, 2, [1, 2, 3, 255]).to_png().unwrap()).unwrap();
        p
    }

    #[test]
    fn etapes_ordre_et_bornes() {
        let mut p = Procedure::nouvelle("Installer\u{0}", "2026-12-28");
        assert_eq!(p.titre, "Installer");
        assert_eq!(p.ajouter("a.png".into(), "un"), 1);
        assert_eq!(p.ajouter("b.png".into(), "deux"), 2);
        assert_eq!(p.ajouter("c.png".into(), &"x".repeat(5000)), 3);
        assert_eq!(p.etapes[2].legende.len(), MAX_LEGENDE);
        p.deplacer(2, 0);
        assert_eq!(p.etapes[0].image, PathBuf::from("c.png"));
        p.retirer(0);
        p.legende(0, "UN");
        assert_eq!(p.etapes[0].legende, "UN");
        p.deplacer(0, 9);
        assert_eq!(p.etapes.len(), 2);
    }

    #[test]
    fn markdown() {
        let d = tempfile::tempdir().unwrap();
        let mut p = Procedure::nouvelle("Mise à jour [urgent]", "2026-12-28");
        p.ajouter(img(d.path(), "1.png"), "Ouvrir *Paramètres*\n<script>x</script>");
        p.ajouter(img(d.path(), "2.png"), "");
        let out = tempfile::tempdir().unwrap();
        let md = p.exporter_markdown(out.path(), "../proc", Lang::Fr).unwrap();
        assert_eq!(md.file_name().unwrap(), "_proc.md");
        let t = std::fs::read_to_string(&md).unwrap();
        assert!(t.starts_with("# Mise à jour \\[urgent\\]\n"));
        assert!(t.contains("## Étape 1\n\nOuvrir \\*Paramètres\\*  \n&lt;script\\>x&lt;/script\\>  \n"));
        assert!(t.contains("![Étape 2](_proc-images/etape-02.png)"));
        assert!(out.path().join("_proc-images/etape-01.png").exists());
    }

    #[test]
    fn html_autonome_et_echappe() {
        let d = tempfile::tempdir().unwrap();
        let mut p = Procedure::nouvelle("<b>Titre</b> & co", "");
        p.ajouter(img(d.path(), "1.png"), "a\"b'<img src=x onerror=alert(1)>");
        let h = p.html(Lang::En).unwrap();
        assert!(h.contains("<title>&lt;b&gt;Titre&lt;/b&gt; &amp; co</title>"));
        assert!(h.contains("a&quot;b&#39;&lt;img src=x onerror=alert(1)&gt;"));
        assert!(!h.contains("<img src=x"));
        assert!(h.contains("default-src 'none'"));
        assert!(h.contains("src=\"data:image/png;base64,iVBORw0KGgo"));
        assert!(h.contains("Step 1") && h.contains("lang=\"en\""));
        assert!(!h.contains("http://") && !h.contains("https://"));
    }

    #[test]
    fn html_refuse_un_fichier_non_png() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("x.png");
        std::fs::write(&f, b"<svg onload=alert(1)>").unwrap();
        let mut p = Procedure::nouvelle("t", "");
        p.ajouter(f, "");
        assert!(p.html(Lang::Fr).is_err());
    }

    #[test]
    fn markdown_refuse_un_fichier_quelconque() {
        let d = tempfile::tempdir().unwrap();
        let faux = d.path().join("secret.txt");
        std::fs::write(&faux, b"root:x:0:0").unwrap();
        for chemin in [faux, PathBuf::from("/proc/self/environ"), PathBuf::from("/dev/zero")] {
            let mut p = Procedure::nouvelle("t", "");
            p.ajouter(chemin.clone(), "");
            assert!(p.exporter_markdown(d.path(), "x", Lang::Fr).is_err(), "{}", chemin.display());
            assert!(p.html(Lang::Fr).is_err(), "{}", chemin.display());
        }
        assert!(!d.path().join("x-images/etape-01.png").exists());
    }

    #[test]
    fn enregistrer_charger() {
        let d = tempfile::tempdir().unwrap();
        let mut p = Procedure::nouvelle("t", "2026-12-28");
        p.ajouter("a.png".into(), "l");
        let f = d.path().join("sous/procedure.json");
        p.enregistrer(&f).unwrap();
        assert_eq!(Procedure::charger(&f).unwrap(), p);
        assert!(Procedure::charger(&d.path().join("absent.json")).is_none());
    }
}
