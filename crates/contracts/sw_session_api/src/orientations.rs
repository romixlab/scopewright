//! `session.orientations`: how the numbers of a track say an orientation, and the model that turns by them (TL-384, TL-385).

use crate::SessionError;
#[cfg(feature = "std")]
use sw_api_types::DataPathOwned;
use sw_api_types::{DataPath, TrackId};
use ww_api::prelude::*;
use ww_si::prefix::One;
use ww_si::units::{Channel, Degree, Item};
use ww_si::{Count, Fixed, Index};

/// Longest name of an orientation or of its frame, in bytes.
pub const ORIENTATION_NAME_MAX: usize = 128;
/// Longest path of a field that holds a number of an orientation, in bytes.
pub const ORIENTATION_FIELD_MAX: usize = 256;
/// Longest text about an orientation, in bytes.
pub const ORIENTATION_WORDS_MAX: usize = 1_000;
/// The angles of an orientation told by angles.
pub const ORIENTATION_ANGLES: usize = 3;
/// The numbers of a rotation matrix.
pub const ORIENTATION_CELLS: usize = 9;

/// An angle in degrees.
pub type MountingAngle = Fixed<Degree, One, f64>;

/// The orientations of the tracks of the caller's session: how the numbers of a track say how a thing is turned. The lane of such a
/// track draws it as small models, and the view `orientation` as a large one.
#[ww_trait(local = "Orientations")]
pub trait OrientationsApi {
    /// What the numbers of `track` mean as an orientation, what says so, and the model that turns by them. Where they mean none,
    /// `why` tells the reason, which is no error.
    #[effect(read)]
    fn get(track: TrackId) -> Result<TrackOrientationInfo<'i>, SessionError>;

    /// Has the numbers of `track` say `orientation`, in place of what they said, all orientations of the track. Refused, and
    /// nothing changed, where a number it names is not there. Kept with the project, and undone as any edit.
    ///
    /// A quaternion `w, x, y, z` in the channels 0 to 3: `form` is `{"Quaternion":{"w":{"at":{"Channel":0}}, ...}}`, `direction`
    /// is `BodyToWorld` and `up` is `PlusZ`.
    #[effect(edit)]
    fn set(track: TrackId, orientation: Orientation<'i>) -> Result<(), SessionError>;

    /// Takes away what `track` was told to say: names of its numbers such as `qw, qx, qy, qz` count again. Undone as any edit.
    #[effect(edit)]
    fn clear(track: TrackId) -> Result<(), SessionError>;

    /// Has the mesh `file` of the project turn as `track` says, its X the nose and its Z the top; `None` for the built-in body. Put
    /// the file there first with `data.put_file`. Kept with the project, and undone as any edit.
    #[effect(edit)]
    fn set_model(track: TrackId, file: Option<DataPath<'i>>) -> Result<(), SessionError>;
}

/// What the numbers of a track mean as an orientation.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct TrackOrientationInfo<'i> {
    /// The orientation its lane draws; `None` where it says none.
    pub orientation: Option<Orientation<'i>>,
    /// The same in words: `wxyz, body to world, Z up`; empty without one.
    pub words: MaxLen<&'i str, ORIENTATION_WORDS_MAX>,
    /// Whether the project keeps it; else the names of the numbers say it.
    pub is_kept: bool,
    /// How many orientations the project keeps for the track beside it. `set` and `clear` take those away too.
    pub others: Count<Item, u32>,
    /// Why there is none; `None` where there is one.
    pub why: Option<MaxLen<&'i str, ORIENTATION_WORDS_MAX>>,
    /// The mesh file that turns; `None` for the built-in body.
    pub model: Option<DataPath<'i>>,
}

/// How the numbers of a track say an orientation.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct Orientation<'i> {
    /// What the numbers are, and where each is read.
    pub form: OrientationForm<'i>,
    /// Which way they turn.
    pub direction: OrientationDirection,
    /// The axis of the world that points up.
    pub up: OrientationUp,
    /// How the sensor sits on the thing; `None` where its axes are those of the thing.
    pub mounting: Option<OrientationMounting>,
    /// What tells it from others, such as `gripper`; `None` for no name.
    pub name: Option<MaxLen<&'i str, ORIENTATION_NAME_MAX>>,
    /// The frame it is given in, such as `odom`; `None` where nobody named it.
    pub frame: Option<MaxLen<&'i str, ORIENTATION_NAME_MAX>>,
}

/// What the numbers of an orientation are.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum OrientationForm<'i> {
    /// A quaternion.
    Quaternion {
        /// Its real part.
        w: OrientationNumber<'i>,
        /// Its part along X.
        x: OrientationNumber<'i>,
        /// Its part along Y.
        y: OrientationNumber<'i>,
        /// Its part along Z.
        z: OrientationNumber<'i>,
    },
    /// Three angles, turned in this order. Roll, pitch and yaw of ROS and URDF are `X`, `Y`, `Z` about `Fixed` axes.
    Angles {
        /// The axis of the first angle.
        first: OrientationAxis,
        /// The axis of the second, not that of the first.
        second: OrientationAxis,
        /// The axis of the third, not that of the second.
        third: OrientationAxis,
        /// Whether the axes turn along.
        about: OrientationAbout,
        /// The unit of the angles; `None` for the one the track tells, else radians.
        unit: Option<OrientationUnit>,
        /// The three angles, in this order.
        values: MaxLen<RefVec<'i, OrientationNumber<'i>>, ORIENTATION_ANGLES>,
    },
    /// A rotation matrix, whose columns are the turned axes.
    Matrix {
        /// Its nine numbers, by rows.
        values: MaxLen<RefVec<'i, OrientationNumber<'i>>, ORIENTATION_CELLS>,
    },
}

/// Where a number of an orientation is read.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct OrientationNumber<'i> {
    /// Another track that holds it; `None` for the track itself.
    pub track: Option<TrackId>,
    /// Which number of the track.
    pub at: OrientationPart<'i>,
}

/// Which number of a track.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum OrientationPart<'i> {
    /// The channel of a series, 0 the first.
    Channel(Index<Channel, u32>),
    /// The field of an item at this path, such as `q.w`; `session.fields.of_track` lists them.
    Field(MaxLen<&'i str, ORIENTATION_FIELD_MAX>),
}

/// An axis to turn about.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum OrientationAxis {
    /// The X axis.
    X,
    /// The Y axis.
    Y,
    /// The Z axis.
    Z,
}

/// Whether the axes of three angles turn along.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum OrientationAbout {
    /// They stay those of the world.
    Fixed,
    /// Each is that of the thing as the angles before turned it.
    Turning,
}

/// The unit of angles.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum OrientationUnit {
    /// Radians.
    Radians,
    /// Degrees.
    Degrees,
    /// Turns.
    Turns,
}

/// Which way the numbers of an orientation turn.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum OrientationDirection {
    /// What the body sees into the world.
    BodyToWorld,
    /// What the world sees into the body.
    WorldToBody,
}

/// The axis of the world that points up.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum OrientationUp {
    /// X up.
    PlusX,
    /// X down.
    MinusX,
    /// Y up.
    PlusY,
    /// Y down.
    MinusY,
    /// Z up, as east, north, up.
    PlusZ,
    /// Z down, as north, east, down.
    MinusZ,
}

/// How a sensor sits on the thing: turned from the axes of the thing about X, then Y, then Z, which stay where they are. X is the nose
/// of the thing, Y its left side, Z its top. A sensor upside down has a roll of 180 degrees.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq))]
pub struct OrientationMounting {
    /// About X.
    pub roll: MountingAngle,
    /// About Y.
    pub pitch: MountingAngle,
    /// About Z.
    pub yaw: MountingAngle,
}

/// `Orientations`, the level as an async trait, generated with the area's.
#[cfg(feature = "local")]
pub use crate::local::{Orientations, OrientationsDyn};
