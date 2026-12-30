// SPDX-License-Identifier: AGPL-3.0-or-later
//! Réglages de kliche : un fichier `reglages.json` dans le dossier de configuration de l'utilisateur
//! (`~/.config/kliche/` sous Linux, `%APPDATA%\kliche\` sous Windows), ou `kliche-data/` à côté de l'exécutable en
//! mode portable. Chaque valeur est contrôlée au chargement : une valeur absente ou invalide reprend sa valeur par
//! défaut, jamais d'erreur bloquante.

use std::path::{Path, PathBuf};

use crate::masque::Regles;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Suit le thème du système, en direct.
    #[default]
    Auto,
    Clair,
    Sombre,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Langue {
    /// Langue du système.
    #[default]
    Auto,
    Fr,
    En,
}

/// Raccourcis globaux (texte lu par le module de raccourcis de l'appli : `Ctrl+Shift+1`, `Alt+PrintScreen`…).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Raccourcis {
    pub zone: String,
    pub fenetre: String,
    pub ecran: String,
    /// Refaire la dernière zone.
    pub meme_zone: String,
}

impl Default for Raccourcis {
    fn default() -> Self {
        Raccourcis {
            zone: "Ctrl+Shift+1".into(),
            fenetre: "Ctrl+Shift+2".into(),
            ecran: "Ctrl+Shift+3".into(),
            meme_zone: "Ctrl+Shift+4".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Reglages {
    pub langue: Langue,
    pub theme: Theme,
    /// Dossier des captures (vide = dossier par défaut : `Images/kliche`).
    pub dossier: PathBuf,
    /// Modèle du nom des fichiers (voir `nommage`).
    pub modele_nom: String,
    /// Copier chaque capture dans le presse-papiers.
    pub presse_papiers: bool,
    /// Enregistrer chaque capture dans le dossier sans rien demander.
    pub enregistrer: bool,
    /// Ouvrir l'éditeur d'annotations après la capture (sinon : copie + fichier, et c'est tout).
    pub ouvrir_editeur: bool,
    /// Lire le texte et proposer les masques automatiques à chaque capture.
    pub masquage_auto: bool,
    pub regles: Regles,
    /// Couleur des masques automatiques (aplat opaque).
    pub couleur_masque: [u8; 4],
    pub raccourcis: Raccourcis,
    /// Garder les captures de l'historique ce nombre de jours (0 = toujours).
    pub retention_jours: u32,
    /// Recherche des mises à jour : `None` = jamais demandé (aucune requête), `Some(true)` = au démarrage puis
    /// toutes les 24 h, `Some(false)` = au clic seulement.
    pub maj_auto: Option<bool>,
    /// Horodatage (secondes Unix) de la dernière recherche réussie.
    pub maj_vue: Option<i64>,
    /// Dernière zone capturée (pour « même zone »), en pixels du bureau.
    pub derniere_zone: Option<crate::image::Rect>,
}

impl Default for Reglages {
    fn default() -> Self {
        Reglages {
            langue: Langue::Auto,
            theme: Theme::Auto,
            dossier: PathBuf::new(),
            modele_nom: crate::nommage::MODELE_DEFAUT.into(),
            presse_papiers: true,
            enregistrer: true,
            ouvrir_editeur: true,
            masquage_auto: true,
            regles: Regles::default(),
            couleur_masque: [17, 17, 17, 255],
            raccourcis: Raccourcis::default(),
            retention_jours: 0,
            maj_auto: None,
            maj_vue: None,
            derniere_zone: None,
        }
    }
}

impl Reglages {
    /// Lit le fichier **valeur par valeur** : une valeur invalide (type, valeur inconnue d'une autre version)
    /// reprend sa valeur par défaut sans emporter les autres (la liste d'hôtes à masquer, notamment). Fichier
    /// absent = valeurs par défaut ; fichier qui n'est pas du JSON = gardé en `reglages.json.bak` avant que le
    /// prochain enregistrement ne le remplace. Les valeurs reçues sont ensuite contrôlées.
    pub fn charger(chemin: &Path) -> Reglages {
        let Ok(b) = std::fs::read(chemin) else { return Reglages::default() };
        let mut r = match serde_json::from_slice::<serde_json::Value>(&b) {
            Ok(serde_json::Value::Object(lu)) => Reglages::depuis_objet(lu),
            _ => {
                let mut bak = chemin.as_os_str().to_os_string();
                bak.push(".bak");
                let _ = crate::ecrire_atomique(Path::new(&bak), &b);
                Reglages::default()
            }
        };
        r.controler();
        r
    }

    fn depuis_objet(lu: serde_json::Map<String, serde_json::Value>) -> Reglages {
        let Ok(serde_json::Value::Object(mut obj)) = serde_json::to_value(Reglages::default()) else {
            return Reglages::default();
        };
        let valide = |o: &serde_json::Map<String, serde_json::Value>| {
            serde_json::from_value::<Reglages>(serde_json::Value::Object(o.clone())).is_ok()
        };
        fusionner(&mut obj, &[], lu, &valide);
        serde_json::from_value(serde_json::Value::Object(obj)).unwrap_or_default()
    }

    pub fn enregistrer(&self, chemin: &Path) -> std::io::Result<()> {
        if let Some(d) = chemin.parent() {
            crate::creer_dossier_prive(d)?;
        }
        crate::ecrire_atomique(chemin, &serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?)
    }

    /// Ramène chaque valeur dans son domaine.
    pub fn controler(&mut self) {
        let d = Reglages::default();
        if self.modele_nom.trim().is_empty() || self.modele_nom.len() > 120 {
            self.modele_nom = d.modele_nom;
        }
        // un dossier relatif serait résolu depuis le dossier courant, imprévisible : refusé
        if !self.dossier.as_os_str().is_empty() && !self.dossier.is_absolute() {
            self.dossier = PathBuf::new();
        }
        self.retention_jours = self.retention_jours.min(3650);
        self.couleur_masque[3] = 255;
        self.regles.liste = self
            .regles
            .liste
            .iter()
            .map(|s| s.chars().filter(|c| !c.is_control()).take(253).collect::<String>().trim().to_string())
            .filter(|s| s.len() >= 2)
            .take(500)
            .collect();
        for r in [&mut self.raccourcis.zone, &mut self.raccourcis.fenetre, &mut self.raccourcis.ecran, &mut self.raccourcis.meme_zone] {
            if r.len() > 60 {
                r.clear();
            }
        }
        if let Some(z) = self.derniere_zone
            && (z.is_empty() || z.w > crate::image::MAX_COTE || z.h > crate::image::MAX_COTE)
        {
            self.derniere_zone = None;
        }
    }

    /// Dossier des captures effectif.
    pub fn dossier_captures(&self, images_utilisateur: Option<&Path>, donnees: &Path) -> PathBuf {
        if !self.dossier.as_os_str().is_empty() {
            return self.dossier.clone();
        }
        match images_utilisateur {
            Some(i) => i.join("kliche"),
            None => donnees.join("captures"),
        }
    }
}

/// Reporte dans `racine` (au chemin `chemin`) chaque valeur de `lu` qui laisse l'ensemble valide ; un objet
/// imbriqué (règles, raccourcis) est repris clé par clé de la même façon.
fn fusionner(
    racine: &mut serde_json::Map<String, serde_json::Value>,
    chemin: &[String],
    lu: serde_json::Map<String, serde_json::Value>,
    valide: &dyn Fn(&serde_json::Map<String, serde_json::Value>) -> bool,
) {
    fn noeud<'a>(
        r: &'a mut serde_json::Map<String, serde_json::Value>,
        chemin: &[String],
    ) -> Option<&'a mut serde_json::Map<String, serde_json::Value>> {
        let mut m = r;
        for k in chemin {
            m = m.get_mut(k)?.as_object_mut()?;
        }
        Some(m)
    }
    for (k, v) in lu {
        let imbrique = noeud(racine, chemin).and_then(|m| m.get(&k)).is_some_and(serde_json::Value::is_object);
        if let (true, serde_json::Value::Object(sous)) = (imbrique, &v) {
            let mut c = chemin.to_vec();
            c.push(k);
            fusionner(racine, &c, sous.clone(), valide);
            continue;
        }
        let mut essai = racine.clone();
        if let Some(m) = noeud(&mut essai, chemin) {
            m.insert(k, v);
            if valide(&essai) {
                *racine = essai;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_valeur_invalide_n_emporte_pas_les_autres() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("reglages.json");
        std::fs::write(&p, r#"{"retention_jours": -1, "theme": "violet", "regles": {"liste": ["srv-dc01"], "ipv4": "oui"}}"#).unwrap();
        let r = Reglages::charger(&p);
        assert_eq!(r.regles.liste, vec!["srv-dc01".to_string()]);
        assert!(r.regles.ipv4);
        assert_eq!(r.retention_jours, 0);
    }

    #[test]
    fn fichier_illisible_garde_en_bak() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("reglages.json");
        std::fs::write(&p, b"{ pas du json").unwrap();
        let _ = Reglages::charger(&p);
        assert_eq!(std::fs::read(d.path().join("reglages.json.bak")).unwrap(), b"{ pas du json");
    }

    #[test]
    fn defaut_si_absent_ou_casse() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(Reglages::charger(&d.path().join("absent.json")), Reglages::default());
        let f = d.path().join("r.json");
        std::fs::write(&f, b"{pas du json").unwrap();
        assert_eq!(Reglages::charger(&f), Reglages::default());
    }

    #[test]
    fn valeurs_controlees() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("r.json");
        std::fs::write(
            &f,
            br#"{"theme":"sombre","dossier":"relatif/x","modele_nom":"","retention_jours":999999,
                "couleur_masque":[1,2,3,0],"regles":{"ipv4":false,"liste":["a","srv-01","  x.lan  "]},
                "raccourcis":{"zone":"Ctrl+Shift+5"},"derniere_zone":{"x":0,"y":0,"w":0,"h":5},"inconnu":1}"#,
        )
        .unwrap();
        let r = Reglages::charger(&f);
        assert_eq!(r.theme, Theme::Sombre);
        assert_eq!(r.dossier, PathBuf::new());
        assert_eq!(r.modele_nom, crate::nommage::MODELE_DEFAUT);
        assert_eq!(r.retention_jours, 3650);
        assert_eq!(r.couleur_masque, [1, 2, 3, 255]);
        assert!(!r.regles.ipv4 && r.regles.email);
        assert_eq!(r.regles.liste, vec!["srv-01", "x.lan"]);
        assert_eq!(r.raccourcis.zone, "Ctrl+Shift+5");
        assert_eq!(r.raccourcis.ecran, "Ctrl+Shift+3");
        assert_eq!(r.derniere_zone, None);
        assert_eq!(r.maj_auto, None, "jamais de recherche de mise à jour sans accord");
    }

    #[test]
    fn aller_retour_et_dossier() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("sous/r.json");
        let mut r = Reglages { maj_auto: Some(false), ..Reglages::default() };
        r.enregistrer(&f).unwrap();
        assert_eq!(Reglages::charger(&f), r);
        assert_eq!(r.dossier_captures(Some(Path::new("/home/u/Images")), d.path()), PathBuf::from("/home/u/Images/kliche"));
        assert_eq!(r.dossier_captures(None, d.path()), d.path().join("captures"));
        r.dossier = d.path().join("ici");
        assert_eq!(r.dossier_captures(None, d.path()), d.path().join("ici"));
    }
}
