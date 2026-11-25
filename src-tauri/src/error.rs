use serde::{Serialize, Serializer};

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    Msg(String),
    /// Erreur structurée avec identifiant traduisible côté interface (`[CODE:<tag>] <détail>`).
    #[error("[CODE:{code}] {detail}")]
    Coded {
        code: &'static str,
        detail: String,
    },
    #[error("Erreur de fichier : {0}")]
    Io(#[from] std::io::Error),
    #[error("Archive invalide : {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("JSON invalide : {0}")]
    Json(#[from] serde_json::Error),
}

// Tauri exige que l'erreur d'une commande soit sérialisable : on renvoie le message texte.
impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

pub type Result<T> = std::result::Result<T, AppError>;

pub fn msg<T>(text: impl Into<String>) -> Result<T> {
    Err(AppError::Msg(text.into()))
}

pub fn coded<T>(code: &'static str, detail: impl Into<String>) -> Result<T> {
    Err(AppError::Coded {
        code,
        detail: detail.into(),
    })
}
