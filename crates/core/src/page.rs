use serde::{Deserialize, Serialize};

use crate::Rect;

/// Voce di indice (segnalibro).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Outline {
    pub title: String,
    pub level: u16,
    pub page: Option<u32>,
    pub y: Option<f32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum LinkTarget {
    Page(u32, Option<f32>),
    Uri(String),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Link {
    pub rect: Rect,
    pub target: LinkTarget,
}

/// Immagine di una pagina con i pixel in RGBA.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Picture {
    pub rect: Rect,
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

/// Ciò che serve oltre al testo per ricostruire l'impaginazione.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PageObjects {
    pub pictures: Vec<Picture>,
    /// Tracciati sottili orizzontali o verticali: i bordi delle tabelle.
    pub rules: Vec<Rect>,
    /// Tracciati con curve o linee oblique: pezzi di disegni.
    pub drawings: Vec<Rect>,
    /// Dove stanno le immagini, anche quando i loro pixel non servono.
    pub images: Vec<Rect>,
}
