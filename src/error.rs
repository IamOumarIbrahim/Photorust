use thiserror::Error;

#[derive(Debug, Error)]
pub enum PhotoRustError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("TOML deserialization error: {0}")]
    TomlDe(#[from] toml::de::Error),

    #[error("TOML serialization error: {0}")]
    TomlSer(#[from] toml::ser::Error),

    #[error("Image error: {0}")]
    Image(#[from] image::ImageError),

    #[error("Project not found: {0}")]
    ProjectNotFound(String),

    #[error("Resolution {0} is outside 1 to 2400 pixels per inch")]
    BadResolution(f32),
    #[error("There is no guide {0}")]
    NoGuide(usize),
    #[error("A guide at {position} px is outside the canvas (0 to {limit})")]
    GuideOutside { position: i32, limit: i32 },

    #[error("No active project is currently open")]
    NoActiveProject,

    #[error("Invalid canvas dimensions: {width}x{height} (must be between 16 and 8192)")]
    InvalidCanvasSize { width: u32, height: u32 },

    #[error("Invalid layer index: {0}")]
    InvalidLayerIndex(usize),

    #[error("Cannot delete the last remaining layer")]
    CannotDeleteLastLayer,
    #[error("Nothing to fade: change the pixels of a layer first")]
    NothingToFade,
    #[error("Enter a value from 1 to {0}")]
    BadAmount(u32),
    #[error("Nothing outside the selection to fill from, or the layer cannot be painted")]
    NothingToFill,
    #[error("The picture changed while filling, so nothing was applied")]
    FillOutdated,
    #[error("No filter has been used yet")]
    NoLastFilter,
    #[error("Make a selection first")]
    NoSelection,
    #[error("A channel with that name exists")]
    ChannelExists,
    #[error("The layer is locked")]
    LayerLocked,
    #[error("{0}")]
    Timelapse(String),
    #[error("The path encloses nothing")]
    EmptyPath,
    #[error("Rasterize the type layer first (Layer > Rasterize Type)")]
    TypeLayer,
    #[error("The shape lies outside the layer")]
    OutsideLayer,
    #[error("This layer has no pixels")]
    NoPixels,
    #[error("Groups cannot be nested, and only grouped layers can be ungrouped")]
    NestedGroup,

    #[error("Engine is already stopped")]
    EngineStopped,
}

pub type Result<T> = std::result::Result<T, PhotoRustError>;
