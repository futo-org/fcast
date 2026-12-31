pub use prost;
use serde::{Deserialize, Serialize, de, ser};
use serde_json::{Value, json};

pub mod protos {
    include!(concat!(env!("OUT_DIR"), "/protos.rs"));
}

pub const HEARTBEAT_NAMESPACE: &str = "urn:x-cast:com.google.cast.tp.heartbeat";
pub const RECEIVER_NAMESPACE: &str = "urn:x-cast:com.google.cast.receiver";
pub const MEDIA_NAMESPACE: &str = "urn:x-cast:com.google.cast.media";
pub const CONNECTION_NAMESPACE: &str = "urn:x-cast:com.google.cast.tp.connection";

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Volume {
    /// Current stream volume level as a value between 0.0 and 1.0 where 1.0 is
    /// the maximum volume.
    pub level: Option<f64>,
    /// Whether the Cast device is muted, independent of the volume level
    pub muted: Option<bool>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub enum StreamType {
    #[serde(rename = "NONE")]
    None,
    #[serde(rename = "BUFFERED")]
    Buffered,
    #[serde(rename = "LIVE")]
    Live,
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
pub struct Image {
    pub url: String,
}

/// <https://developers.google.com/cast/docs/media/messages#MovieMediaMetadata>
#[derive(Debug, PartialEq, Clone, Default)]
pub struct MovieMetadata {
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub studio: Option<String>,
    pub images: Option<Vec<Image>>,
    pub release_date: Option<String>,
}

/// <https://developers.google.com/cast/docs/media/messages#TvShowMediaMetadata>
#[derive(Debug, PartialEq, Clone, Default)]
pub struct TvShowMetadata {
    pub series_title: Option<String>,
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub images: Option<Vec<Image>>,
    pub original_airdate: Option<String>,
}

/// <https://developers.google.com/cast/docs/media/messages#MusicTrackMediaMetadata>
#[derive(Debug, PartialEq, Clone, Default)]
pub struct MusicTrackMetadata {
    pub album_name: Option<String>,
    pub title: Option<String>,
    pub album_artist: Option<String>,
    pub artist: Option<String>,
    pub composer: Option<String>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub images: Option<Vec<Image>>,
    pub release_date: Option<String>,
}

/// <https://developers.google.com/cast/docs/media/messages#PhotoMediaMetadata>
#[derive(Debug, PartialEq, Clone, Default)]
pub struct PhotoMetadata {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub location: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub creation_date_time: Option<String>,
    pub images: Option<Vec<Image>>,
}

#[derive(Debug, PartialEq, Clone)]
pub enum Metadata {
    /// <https://developers.google.com/cast/docs/media/messages#GenericMediaMetadata>
    Generic {
        title: Option<String>,
        subtitle: Option<String>,
        images: Option<Vec<Image>>,
        release_date: Option<String>,
    },
    /// <https://developers.google.com/cast/docs/media/messages#MovieMediaMetadata>
    Movie(Box<MovieMetadata>),
    /// <https://developers.google.com/cast/docs/media/messages#TvShowMediaMetadata>
    TvShow(Box<TvShowMetadata>),
    /// <https://developers.google.com/cast/docs/media/messages#MusicTrackMediaMetadata>
    MusicTrack(Box<MusicTrackMetadata>),
    /// <https://developers.google.com/cast/docs/media/messages#PhotoMediaMetadata>
    Photo(Box<PhotoMetadata>),
    /// Any other or future `metadataType` value (such as `5` for audiobook
    /// chapters or `100+` for user-defined metadata), preserved verbatim so
    /// unknown types never reject playback.
    Other {
        metadata_type: u64,
        fields: serde_json::Map<String, Value>,
    },
}

fn insert_opt_str(map: &mut serde_json::Map<String, Value>, key: &str, value: Option<&str>) {
    if let Some(value) = value {
        map.insert(key.to_owned(), Value::String(value.to_owned()));
    }
}

fn insert_opt_u32(map: &mut serde_json::Map<String, Value>, key: &str, value: Option<u32>) {
    if let Some(value) = value {
        map.insert(key.to_owned(), json!(value));
    }
}

fn insert_opt_f64<E: ser::Error>(
    map: &mut serde_json::Map<String, Value>,
    key: &str,
    value: Option<f64>,
) -> Result<(), E> {
    if let Some(value) = value {
        let number = serde_json::Number::from_f64(value)
            .ok_or_else(|| ser::Error::custom(format!("`{key}` must be a finite number")))?;
        map.insert(key.to_owned(), Value::Number(number));
    }
    Ok(())
}

fn insert_opt_images<E: ser::Error>(
    map: &mut serde_json::Map<String, Value>,
    images: Option<&[Image]>,
) -> Result<(), E> {
    if let Some(images) = images {
        let value = serde_json::to_value(images)
            .map_err(|_| ser::Error::custom("failed to serialize `images`"))?;
        map.insert("images".to_owned(), value);
    }
    Ok(())
}

fn opt_str(map: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    map.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn opt_u32(map: &serde_json::Map<String, Value>, key: &str) -> Option<u32> {
    map.get(key)
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
}

fn opt_f64(map: &serde_json::Map<String, Value>, key: &str) -> Option<f64> {
    map.get(key).and_then(Value::as_f64)
}

fn opt_images<E: de::Error>(map: &serde_json::Map<String, Value>) -> Result<Option<Vec<Image>>, E> {
    match map.get("images").and_then(Value::as_array) {
        Some(images) => images
            .iter()
            .map(|maybe_image| serde_json::from_value::<Image>(maybe_image.clone()))
            .collect::<Result<Vec<Image>, serde_json::Error>>()
            .map(Some)
            .map_err(|_| de::Error::custom("`images` is not an array of images")),
        None => Ok(None),
    }
}

impl Serialize for Metadata {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let mut map = serde_json::Map::new();
        match self {
            Metadata::Generic {
                title,
                subtitle,
                images,
                release_date,
            } => {
                map.insert("metadataType".to_owned(), json!(0u64));
                insert_opt_str(&mut map, "title", title.as_deref());
                insert_opt_str(&mut map, "subtitle", subtitle.as_deref());
                insert_opt_images(&mut map, images.as_deref())?;
                insert_opt_str(&mut map, "releaseDate", release_date.as_deref());
            }
            Metadata::Movie(movie) => {
                map.insert("metadataType".to_owned(), json!(1u64));
                insert_opt_str(&mut map, "title", movie.title.as_deref());
                insert_opt_str(&mut map, "subtitle", movie.subtitle.as_deref());
                insert_opt_str(&mut map, "studio", movie.studio.as_deref());
                insert_opt_images(&mut map, movie.images.as_deref())?;
                insert_opt_str(&mut map, "releaseDate", movie.release_date.as_deref());
            }
            Metadata::TvShow(tv_show) => {
                map.insert("metadataType".to_owned(), json!(2u64));
                insert_opt_str(&mut map, "seriesTitle", tv_show.series_title.as_deref());
                insert_opt_str(&mut map, "title", tv_show.title.as_deref());
                insert_opt_str(&mut map, "subtitle", tv_show.subtitle.as_deref());
                insert_opt_u32(&mut map, "season", tv_show.season);
                insert_opt_u32(&mut map, "episode", tv_show.episode);
                insert_opt_images(&mut map, tv_show.images.as_deref())?;
                insert_opt_str(
                    &mut map,
                    "originalAirdate",
                    tv_show.original_airdate.as_deref(),
                );
            }
            Metadata::MusicTrack(track) => {
                map.insert("metadataType".to_owned(), json!(3u64));
                insert_opt_str(&mut map, "albumName", track.album_name.as_deref());
                insert_opt_str(&mut map, "title", track.title.as_deref());
                insert_opt_str(&mut map, "albumArtist", track.album_artist.as_deref());
                insert_opt_str(&mut map, "artist", track.artist.as_deref());
                insert_opt_str(&mut map, "composer", track.composer.as_deref());
                insert_opt_u32(&mut map, "trackNumber", track.track_number);
                insert_opt_u32(&mut map, "discNumber", track.disc_number);
                insert_opt_images(&mut map, track.images.as_deref())?;
                insert_opt_str(&mut map, "releaseDate", track.release_date.as_deref());
            }
            Metadata::Photo(photo) => {
                map.insert("metadataType".to_owned(), json!(4u64));
                insert_opt_str(&mut map, "title", photo.title.as_deref());
                insert_opt_str(&mut map, "artist", photo.artist.as_deref());
                insert_opt_str(&mut map, "location", photo.location.as_deref());
                insert_opt_f64(&mut map, "latitude", photo.latitude)?;
                insert_opt_f64(&mut map, "longitude", photo.longitude)?;
                insert_opt_u32(&mut map, "width", photo.width);
                insert_opt_u32(&mut map, "height", photo.height);
                insert_opt_str(
                    &mut map,
                    "creationDateTime",
                    photo.creation_date_time.as_deref(),
                );
                insert_opt_images(&mut map, photo.images.as_deref())?;
            }
            Metadata::Other {
                metadata_type,
                fields,
            } => {
                map.extend(fields.clone());
                map.insert("metadataType".to_owned(), json!(metadata_type));
            }
        }
        map.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Metadata {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let mut map = serde_json::Map::deserialize(deserializer)?;

        let type_ = map
            .remove("metadataType")
            .ok_or_else(|| de::Error::missing_field("metadataType"))?
            .as_u64()
            .ok_or_else(|| de::Error::custom("`metadataType` is not an integer"))?;

        match type_ {
            0 => Ok(Self::Generic {
                title: opt_str(&map, "title"),
                subtitle: opt_str(&map, "subtitle"),
                images: opt_images(&map)?,
                release_date: opt_str(&map, "releaseDate"),
            }),
            1 => Ok(Self::Movie(Box::new(MovieMetadata {
                title: opt_str(&map, "title"),
                subtitle: opt_str(&map, "subtitle"),
                studio: opt_str(&map, "studio"),
                images: opt_images(&map)?,
                release_date: opt_str(&map, "releaseDate"),
            }))),
            2 => Ok(Self::TvShow(Box::new(TvShowMetadata {
                series_title: opt_str(&map, "seriesTitle"),
                title: opt_str(&map, "title").or_else(|| opt_str(&map, "episodeTitle")),
                subtitle: opt_str(&map, "subtitle"),
                season: opt_u32(&map, "season").or_else(|| opt_u32(&map, "seasonNumber")),
                episode: opt_u32(&map, "episode").or_else(|| opt_u32(&map, "episodeNumber")),
                images: opt_images(&map)?,
                original_airdate: opt_str(&map, "originalAirdate"),
            }))),
            3 => Ok(Self::MusicTrack(Box::new(MusicTrackMetadata {
                album_name: opt_str(&map, "albumName"),
                title: opt_str(&map, "title"),
                album_artist: opt_str(&map, "albumArtist"),
                artist: opt_str(&map, "artist"),
                composer: opt_str(&map, "composer"),
                track_number: opt_u32(&map, "trackNumber"),
                disc_number: opt_u32(&map, "discNumber"),
                images: opt_images(&map)?,
                release_date: opt_str(&map, "releaseDate"),
            }))),
            4 => Ok(Self::Photo(Box::new(PhotoMetadata {
                title: opt_str(&map, "title"),
                artist: opt_str(&map, "artist"),
                location: opt_str(&map, "location"),
                latitude: opt_f64(&map, "latitude"),
                longitude: opt_f64(&map, "longitude"),
                width: opt_u32(&map, "width"),
                height: opt_u32(&map, "height"),
                creation_date_time: opt_str(&map, "creationDateTime"),
                images: opt_images(&map)?,
            }))),
            metadata_type => Ok(Self::Other {
                metadata_type,
                fields: map,
            }),
        }
    }
}

/// <https://developers.google.com/cast/docs/media/messages#MediaInformation>
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct MediaInformation {
    /// Service-specific identifier of the content currently loaded by the media
    /// player. This is a free form string and is specific to the
    /// application. In most cases, this will be the URL to the media, but
    /// the sender can choose to pass a string that the receiver can interpret
    /// properly. Max length: 1k
    #[serde(rename = "contentId")]
    pub content_id: String,
    #[serde(rename = "streamType")]
    pub stream_type: StreamType,
    /// MIME content type of the media being played
    #[serde(rename = "contentType")]
    pub content_type: String,
    pub metadata: Option<Metadata>,
    /// Duration of the currently playing stream in seconds
    pub duration: Option<f64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdleReason {
    /// A sender requested to stop playback using the STOP command
    #[serde(rename = "CANCELLED")]
    Cancelled,
    /// A sender requested playing a different media using the LOAD command
    #[serde(rename = "INTERRUPTED")]
    Interrupted,
    /// The media playback completed
    #[serde(rename = "FINISHED")]
    Finished,
    /// The media was interrupted due to an error, for example a network
    /// failure while downloading
    #[serde(rename = "ERROR")]
    Error,
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq, Clone, Copy)]
pub enum PlayerState {
    /// Player has not been loaded yet
    #[serde(rename = "IDLE")]
    Idle,
    /// Player is actively playing content
    #[serde(rename = "PLAYING")]
    Playing,
    /// Player is in PLAY mode but not actively playing content (currentTime is
    /// not changing)
    #[serde(rename = "BUFFERING")]
    Buffering,
    /// Player is paused
    #[serde(rename = "PAUSED")]
    Paused,
}

/// Describes the current status of the media artifact with respect to the
/// session.
///
/// <https://developers.google.com/cast/docs/media/messages#MediaStatus>
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct MediaStatus {
    /// Unique ID for the playback of this specific session. This ID is set by
    /// the receiver at LOAD and can be used to identify a specific instance
    /// of a playback. For example, two playbacks of "Wish you were here"
    /// within the same session would each have a unique mediaSessionId.
    #[serde(rename = "mediaSessionId")]
    pub media_session_id: u64,
    /// optional (for status messages) Full description of the content that is
    /// being played back. Only be returned in a status messages if the
    /// MediaInformation has changed.
    pub media: Option<MediaInformation>,
    /// Indicates whether the media time is progressing, and at what rate. This
    /// is independent of the player state since the media time can stop in
    /// any state. 1.0 is regular time, 0.5 is slow motion
    #[serde(rename = "playbackRate")]
    pub playback_rate: f64,
    #[serde(rename = "playerState")]
    pub player_state: PlayerState,
    /// optional If the playerState is IDLE and the reason it became IDLE is
    /// known, this property is provided. It is absent when the player is IDLE
    /// because it just started, and should be absent in any other state.
    #[serde(rename = "idleReason")]
    pub idle_reason: Option<IdleReason>,
    /// The current position of the media player since the beginning of the
    /// content, in seconds. If this a live stream content, then this field
    /// represents the time in seconds from the beginning of the event that
    /// should be known to the player.
    #[serde(rename = "currentTime")]
    pub current_time: f64,
    /// Flags describing which media commands the media player supports:
    ///
    /// * 1  Pause
    /// * 2  Seek
    /// * 4  Stream volume
    /// * 8  Stream mute
    /// * 16  Skip forward
    /// * 32  Skip backward
    ///
    /// Combinations are summations, for example
    /// Pause+Seek+StreamVolume+Mute == 15.
    #[serde(rename = "supportedMediaCommands")]
    pub supported_media_commands: u64,
    /// Stream volume
    pub volume: Volume,
}

/// <https://developers.google.com/cast/docs/reference/web_sender/chrome.cast.media.QueueItem>
#[derive(Serialize, Deserialize, Debug)]
pub struct QueueItem {
    /// Whether the media will automatically play.
    pub autoplay: bool,
    pub media: MediaInformation,
    /// Playback duration of the item in seconds. If it is larger than the
    /// actual duration - startTime it will be limited to the actual
    /// duration - startTime. It can be negative, in such case the duration will
    /// be the actual item duration minus the duration provided. A duration
    /// of value zero effectively means that the item will not be played.
    #[serde(rename = "playbackDuration")]
    pub playback_duration: i32,
    // This parameter is a hint for the receiver to preload this media item before it is played. It
    // allows for a smooth transition between items played from the queue.
    //
    // The time is expressed in seconds, relative to the beginning of this item playback (usually
    // the end of the previous item playback). Only positive values are valid. For example, if
    // the value is 10 seconds, this item will be preloaded 10 seconds before the previous item
    // has finished. The receiver will try to honor this value but will not guarantee it, for
    // example if the value is larger than the previous item duration the receiver may just
    // preload this item shortly after the previous item has started playing (there will never be
    // two items being preloaded in parallel). Also, if an item is inserted in the queue just
    // after the currentItem and the time to preload is higher than the time left on the
    // currentItem, the preload will just happen as soon as possible. #[serde(rename =
    // "preloadTime")] pub preload_time: f64,
    /// Seconds from the beginning of the media to start playback.
    #[serde(rename = "startTime")]
    pub start_time: f64,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct NamespaceMap {
    pub name: String,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct Application {
    #[serde(rename = "appId")]
    pub app_id: String,
    #[serde(rename = "appType")]
    pub app_type: Option<String>,
    #[serde(rename = "displayName")]
    pub display_name: Option<String>,
    #[serde(rename = "iconUrl")]
    pub icon_url: Option<String>,
    #[serde(rename = "isIdleScreen")]
    pub is_idle_screen: Option<bool>,
    #[serde(rename = "launchedFromCloud")]
    pub launched_from_cloud: Option<bool>,
    pub namespaces: Option<Vec<NamespaceMap>>,
    #[serde(rename = "sessionId")]
    pub session_id: String,
    #[serde(rename = "statusText")]
    pub status_text: Option<String>,
    #[serde(rename = "transportId")]
    pub transport_id: String,
    #[serde(rename = "universalAppId")]
    pub universal_app_id: Option<String>,
}

#[derive(Serialize, Deserialize, Debug)]
pub enum QueueRepeatMode {
    /// Items are played in order, and when the queue is completed (the last
    /// item has ended) the media session is terminated.
    #[serde(rename = "REPEAT_OFF")]
    Off,
    /// The items in the queue will be played indefinitely. When the last item
    /// has ended, the first item will be played again.
    #[serde(rename = "REPEAT_ALL")]
    All,
    /// The current item will be repeated indefinitely.
    #[serde(rename = "REPEAT_SINGLE")]
    Single,
    /// The items in the queue will be played indefinitely. When the last item
    /// has ended, the list of items will be randomly shuffled by the
    /// receiver, and the queue will continue to play starting from the first
    /// item of the shuffled items.
    #[serde(rename = "REPEAT_ALL_AND_SHUFFLE")]
    AllAndShuffle,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct VolumeStatus {
    #[serde(rename = "controlType")]
    pub control_type: String,
    pub level: f64,
    pub muted: bool,
    #[serde(rename = "stepInterval")]
    pub step_interval: f64,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct Status {
    pub applications: Option<Vec<Application>>,
    // TODO: `userEq`
    pub volume: Option<VolumeStatus>,
}

#[derive(Serialize, Deserialize, Debug)]
pub enum InvalidRequestReason {
    #[serde(rename = "INVALID_COMMAND")]
    InvalidCommand,
    #[serde(rename = "DUPLICATE_REQUESTID")]
    DuplicateRequestId,
    #[serde(rename = "INVALID_MEDIA_SESSION_ID")]
    InvalidMediaSessionId,
}

pub mod namespaces {
    use super::*;

    pub trait Namespace {
        fn name(&self) -> &'static str;
    }

    #[derive(Serialize, Deserialize, Debug)]
    #[serde(tag = "type")]
    pub enum Connection {
        #[serde(rename = "CONNECT")]
        Connect {
            #[serde(rename = "connType")]
            conn_type: Option<u64>,
            #[serde(rename = "requestId")]
            request_id: Option<u64>,
        },
        #[serde(rename = "CLOSE")]
        Close,
    }

    impl Namespace for Connection {
        fn name(&self) -> &'static str {
            CONNECTION_NAMESPACE
        }
    }

    #[derive(Serialize, Deserialize, Debug)]
    #[serde(tag = "type")]
    pub enum Heartbeat {
        #[serde(rename = "PING")]
        Ping,
        #[serde(rename = "PONG")]
        Pong,
    }

    impl Namespace for Heartbeat {
        fn name(&self) -> &'static str {
            HEARTBEAT_NAMESPACE
        }
    }

    #[derive(Serialize, Deserialize, Debug)]
    #[serde(tag = "type")]
    pub enum Receiver {
        #[serde(rename = "SET_VOLUME")]
        SetVolume {
            volume: Volume,
            #[serde(rename = "requestId")]
            request_id: u64,
        },
        #[serde(rename = "STOP")]
        StopSession {
            #[serde(rename = "requestId")]
            request_id: u64,
            #[serde(rename = "sessionId")]
            session_id: String,
        },
        #[serde(rename = "LAUNCH")]
        Launch {
            #[serde(rename = "appId")]
            app_id: String,
            #[serde(rename = "requestId")]
            request_id: u64,
        },
        #[serde(rename = "GET_STATUS")]
        GetStatus {
            #[serde(rename = "requestId")]
            request_id: u64,
        },
        #[serde(rename = "RECEIVER_STATUS")]
        Status {
            #[serde(rename = "requestId")]
            request_id: u64,
            status: Status,
        },
        #[serde(rename = "LAUNCH_STATUS")]
        LaunchStatus {
            #[serde(rename = "launchRequestId")]
            request_id: u64,
            status: String,
        },
    }

    impl Namespace for Receiver {
        fn name(&self) -> &'static str {
            RECEIVER_NAMESPACE
        }
    }

    // TODO: can media_session_id be a u64?
    #[derive(Serialize, Deserialize, Debug)]
    #[serde(tag = "type")]
    pub enum Media {
        /// Loads new content into the media player.
        ///
        /// <https://developers.google.com/cast/docs/media/messages#Load>
        #[serde(rename = "LOAD")]
        Load {
            /// ID of the request, to correlate request and response
            #[serde(rename = "requestId")]
            request_id: u64,
            /// Metadata (including contentId) of the media to load
            media: MediaInformation,
            /// If the autoplay parameter is specified, the media player will
            /// begin playing the content when it is loaded. Even if
            /// autoplay is not specified, media player
            /// implementation may choose to begin playback immediately. If
            /// playback is started, the player state in the
            /// response should be set to BUFFERING, otherwise it should
            /// be set to PAUSED. default is true
            #[serde(rename = "autoPlay")]
            auto_play: Option<bool>,
            /// Seconds since beginning of content. If the content is live
            /// content, and position is not specified, the stream
            /// will start at the live position
            #[serde(rename = "currentTime")]
            current_time: Option<f64>,
            /// The media playback rate.
            #[serde(rename = "playbackRate", skip_serializing_if = "Option::is_none")]
            playback_rate: Option<f64>,
        },
        /// Sets the current position in the stream. Triggers a STATUS event
        /// notification to all sender applications. If the position
        /// provided is outside the range of valid positions
        /// for the current content, then the player should pick a valid
        /// position as close to the requested position as possible.
        ///
        /// <https://developers.google.com/cast/docs/media/messages#Seek>
        #[serde(rename = "SEEK")]
        Seek {
            /// ID of the media session where the position of the stream is set
            #[serde(rename = "mediaSessionId")]
            media_session_id: serde_json::Value,
            /// ID of the request, to correlate request and response
            #[serde(rename = "requestId")]
            request_id: u64,
            // TODO: `resumeState`
            #[serde(rename = "currentTime")]
            current_time: Option<f64>,
        },
        /// Begins playback of the content that was loaded with the load call,
        /// playback is continued from the current time position.
        ///
        /// <https://developers.google.com/cast/docs/media/messages#Play>
        #[serde(rename = "PLAY")]
        Resume {
            #[serde(rename = "mediaSessionId")]
            media_session_id: serde_json::Value,
            #[serde(rename = "requestId")]
            request_id: u64,
        },
        /// Pauses playback of the current content. Triggers a STATUS event
        /// notification to all sender applications.
        ///
        /// <https://developers.google.com/cast/docs/media/messages#Pause>
        #[serde(rename = "PAUSE")]
        Pause {
            /// ID of the media session to be paused
            ///
            /// Type seems to either be an integer or a string depending on the
            /// sender implementation.
            #[serde(rename = "mediaSessionId")]
            media_session_id: serde_json::Value,
            /// ID of the request, to use to correlate request/response
            #[serde(rename = "requestId")]
            request_id: u64,
        },
        /// Stops playback of the current content. Triggers a STATUS event
        /// notification to all sender applications. After this command
        /// the content will no longer be loaded and the mediaSessionId
        /// is invalidated.
        ///
        /// <https://developers.google.com/cast/docs/media/messages#Stop>
        #[serde(rename = "STOP")]
        Stop {
            /// ID of the media session for the content to be stopped
            #[serde(rename = "mediaSessionId")]
            media_session_id: Option<serde_json::Value>,
            /// ID of the request, to correlate request and response
            #[serde(rename = "requestId")]
            request_id: u64,
        },
        /// Retrieves the media status.
        ///
        /// <https://developers.google.com/cast/docs/media/messages#GetStatus>
        #[serde(rename = "GET_STATUS")]
        GetStatus {
            /// Media session ID of the media for which the media status should
            /// be returned. If none is provided, then the status
            /// for all media session IDs will be provided.
            #[serde(rename = "mediaSessionId")]
            media_session_id: Option<u64>,
            /// ID of the request, to correlate request and response
            #[serde(rename = "requestId")]
            request_id: u64,
        },
        /// Sent after a state change or after a media status request. Only the
        /// MediaStatus objects that changed or were requested will be
        /// sent.
        ///
        /// <https://developers.google.com/cast/docs/media/messages#MediaStatusMess>
        #[serde(rename = "MEDIA_STATUS")]
        Status {
            /// ID used to correlate this status response with the request that
            /// originated it or 0 if the status message is
            /// spontaneous (not triggered by a sender request). Sender
            /// applications will generate unique request IDs by selecting a
            /// random number and continuously increasing it (they
            /// will not use 0).
            #[serde(rename = "requestId")]
            request_id: u64,
            /// Array of Media Status objects. NOTE: the media element in
            /// MediaStatus will only be returned if it has changed.
            status: Vec<MediaStatus>,
        },
        #[serde(rename = "SET_PLAYBACK_RATE")]
        SetPlaybackRate {
            #[serde(rename = "mediaSessionId")]
            media_session_id: u64,
            #[serde(rename = "requestId")]
            request_id: u64,
            #[serde(rename = "playbackRate")]
            playback_rate: f64,
        },
        #[serde(rename = "QUEUE_LOAD")]
        QueueLoad {
            #[serde(rename = "requestId")]
            request_id: u64,
            /// Array of items to load. It is sorted (first element will be
            /// played first). Must not be null or empty.
            items: Vec<QueueItem>,
            #[serde(rename = "repeatMode")]
            repeat_mode: QueueRepeatMode,
            /// The index of the item in the items array that must be the first
            /// currentItem (the item that will be played first).
            /// Note this is the index of the array (starts at 0) and not the
            /// itemId (as it is not known until the queue is
            /// created). If repeatMode is chrome.cast.media.RepeatMode.OFF
            /// playback will end when the last item in the array is
            /// played (elements before the startIndex will not be played). This
            /// may be useful for continuation scenarios where the
            /// user was already using the sender app and in the middle
            /// decides to cast. In this way the sender app does not need to map
            /// between the local and remote queue positions or
            /// saves one extra request to update the queue.
            #[serde(rename = "startIndex")]
            start_index: u32,
            #[serde(rename = "queueType")]
            queue_type: Option<String>,
        },
        #[serde(rename = "QUEUE_UPDATE")]
        QueueUpdate {
            #[serde(rename = "requestId")]
            request_id: u64,
            #[serde(rename = "mediaSessionId")]
            media_session_id: String,
            jump: Option<i32>,
        },
        /// <https://developers.google.com/cast/docs/media/messages#InvalidPlayerState>
        #[serde(rename = "INVALID_PLAYER_STATE")]
        InvalidPlayerState {
            #[serde(rename = "requestId")]
            request_id: u64,
        },
        /// Sent when the load request failed. The player state will be IDLE.
        ///
        /// <https://developers.google.com/cast/docs/media/messages#LoadFailed>
        #[serde(rename = "LOAD_FAILED")]
        LoadFailed {
            #[serde(rename = "requestId")]
            request_id: u64,
        },
        #[serde(rename = "ERROR")]
        Error {
            #[serde(rename = "requestId")]
            request_id: u64,
            #[serde(rename = "detailedErrorCode")]
            detailed_error_code: Option<u64>,
            reason: Option<String>,
            #[serde(rename = "itemId")]
            item_id: u64,
        },
        /// Sent when the load request was cancelled (a second load request was
        /// received).
        ///
        /// <https://developers.google.com/cast/docs/media/messages#LoadCancelled>
        #[serde(rename = "LOAD_CANCELLED")]
        LoadCancelled {
            #[serde(rename = "requestId")]
            request_id: u64,
        },
        /// Sent when the request is invalid (an unknown request type, for
        /// example).
        ///
        /// <https://developers.google.com/cast/docs/media/messages#InvalidRequest>
        #[serde(rename = "INVALID_REQUEST")]
        InvalidRequest {
            #[serde(rename = "requestId")]
            request_id: u64,
            reason: InvalidRequestReason,
        },
    }

    impl Namespace for Media {
        fn name(&self) -> &'static str {
            MEDIA_NAMESPACE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serde_generic_metadata() {
        let meta = Metadata::Generic {
            title: None,
            subtitle: None,
            images: None,
            release_date: None,
        };
        assert_eq!(
            serde_json::from_str::<Metadata>(&serde_json::to_string(&meta).unwrap()).unwrap(),
            meta,
        );
        let meta = Metadata::Generic {
            title: Some("title".to_owned()),
            subtitle: Some("subtitle".to_owned()),
            images: Some(vec![Image {
                url: "url".to_owned(),
            }]),
            release_date: None,
        };
        assert_eq!(
            serde_json::from_str::<Metadata>(&serde_json::to_string(&meta).unwrap()).unwrap(),
            meta,
        );
    }

    #[test]
    fn load_accepts_all_standard_metadata_types() {
        // Reproduces futo-org/fcast#160: LOAD messages with metadataType 0..=4
        // (Generic, Movie, TvShow, MusicTrack, Photo) must all deserialize and
        // preserve their metadata type when echoed back in MEDIA_STATUS.
        for metadata_type in 0..=4u64 {
            let load = format!(
                r#"{{"type":"LOAD","requestId":1,"media":{{"contentId":"http://10.0.0.2/a.mp3","streamType":"BUFFERED","contentType":"audio/mpeg","metadata":{{"metadataType":{metadata_type},"title":"T"}}}}}}"#
            );
            let msg = serde_json::from_str::<namespaces::Media>(&load).unwrap_or_else(|err| {
                panic!("failed to parse metadataType {metadata_type}: {err}")
            });
            let namespaces::Media::Load { media, .. } = msg else {
                panic!("expected Media::Load");
            };
            let meta = media.metadata.clone().expect("metadata must be present");
            match (metadata_type, &meta) {
                (0, Metadata::Generic { title, .. }) => assert_eq!(title.as_deref(), Some("T")),
                (1, Metadata::Movie(m)) => assert_eq!(m.title.as_deref(), Some("T")),
                (2, Metadata::TvShow(m)) => assert_eq!(m.title.as_deref(), Some("T")),
                (3, Metadata::MusicTrack(m)) => assert_eq!(m.title.as_deref(), Some("T")),
                (4, Metadata::Photo(m)) => assert_eq!(m.title.as_deref(), Some("T")),
                other => panic!("unexpected variant for metadataType {metadata_type}: {other:?}"),
            }

            // Receiver echoes stored MediaInformation back inside MEDIA_STATUS.
            let status_msg = namespaces::Media::Status {
                request_id: 1,
                status: vec![MediaStatus {
                    media_session_id: 42,
                    media: Some(media),
                    playback_rate: 1.0,
                    player_state: PlayerState::Playing,
                    idle_reason: None,
                    current_time: 0.0,
                    supported_media_commands: 0b001111,
                    volume: Volume {
                        level: Some(1.0),
                        muted: Some(false),
                    },
                }],
            };
            let wire = serde_json::to_string(&status_msg).unwrap();
            let raw: Value = serde_json::from_str(&wire).unwrap();
            assert_eq!(
                raw["status"][0]["media"]["metadata"]["metadataType"],
                json!(metadata_type)
            );
            let reparsed = serde_json::from_str::<namespaces::Media>(&wire).unwrap();
            let namespaces::Media::Status { status, .. } = reparsed else {
                panic!("expected Media::Status");
            };
            assert_eq!(
                status[0].media.as_ref().unwrap().metadata.as_ref(),
                Some(&meta)
            );
        }
    }

    #[test]
    fn serde_all_standard_metadata_types_round_trip() {
        let cases = [
            (
                0u64,
                Metadata::Generic {
                    title: None,
                    subtitle: None,
                    images: None,
                    release_date: None,
                },
            ),
            (1, Metadata::Movie(Box::default())),
            (
                1,
                Metadata::Movie(Box::new(MovieMetadata {
                    title: Some("Big Buck Bunny".to_owned()),
                    subtitle: Some("Open Movie".to_owned()),
                    studio: Some("Blender Foundation".to_owned()),
                    images: Some(vec![Image {
                        url: "https://example.com/poster.jpg".to_owned(),
                    }]),
                    release_date: Some("2008-04-10".to_owned()),
                })),
            ),
            (2, Metadata::TvShow(Box::default())),
            (
                2,
                Metadata::TvShow(Box::new(TvShowMetadata {
                    series_title: Some("Example Series".to_owned()),
                    title: Some("Pilot".to_owned()),
                    subtitle: Some("Opening episode".to_owned()),
                    season: Some(1),
                    episode: Some(2),
                    images: Some(vec![Image {
                        url: "https://example.com/ep.jpg".to_owned(),
                    }]),
                    original_airdate: Some("2024-09-01".to_owned()),
                })),
            ),
            (3, Metadata::MusicTrack(Box::default())),
            (
                3,
                Metadata::MusicTrack(Box::new(MusicTrackMetadata {
                    album_name: Some("Discovery".to_owned()),
                    title: Some("Aerodynamic".to_owned()),
                    album_artist: Some("Daft Punk".to_owned()),
                    artist: Some("Daft Punk".to_owned()),
                    composer: Some("Bangalter / de Homem-Christo".to_owned()),
                    track_number: Some(2),
                    disc_number: Some(1),
                    images: Some(vec![Image {
                        url: "https://example.com/cover.jpg".to_owned(),
                    }]),
                    release_date: Some("2001-03-12".to_owned()),
                })),
            ),
            (4, Metadata::Photo(Box::default())),
            (
                4,
                Metadata::Photo(Box::new(PhotoMetadata {
                    title: Some("Sunset".to_owned()),
                    artist: Some("Photographer".to_owned()),
                    location: Some("Seattle, WA".to_owned()),
                    latitude: Some(47.6062),
                    longitude: Some(-122.3321),
                    width: Some(3840),
                    height: Some(2160),
                    creation_date_time: Some("2025-06-01T19:30:00Z".to_owned()),
                    images: Some(vec![Image {
                        url: "https://example.com/thumb.jpg".to_owned(),
                    }]),
                })),
            ),
        ];

        for (expected_type, meta) in cases {
            let encoded = serde_json::to_string(&meta).unwrap();
            let raw: Value = serde_json::from_str(&encoded).unwrap();
            assert_eq!(raw["metadataType"], json!(expected_type));
            assert_eq!(serde_json::from_str::<Metadata>(&encoded).unwrap(), meta);
        }
    }

    #[test]
    fn vlc_music_track_load_payload_deserializes() {
        let load = r#"{
            "type": "LOAD",
            "requestId": 7,
            "media": {
                "contentId": "http://10.0.0.2:8010/stream",
                "streamType": "BUFFERED",
                "contentType": "audio/mpeg",
                "metadata": {
                    "metadataType": 3,
                    "title": "Wish You Were Here",
                    "artist": "Pink Floyd",
                    "albumName": "Wish You Were Here",
                    "images": [{"url": "http://10.0.0.2:8010/art.jpg", "width": 500, "height": 500}]
                }
            }
        }"#;
        let namespaces::Media::Load { media, .. } = serde_json::from_str(load).unwrap() else {
            panic!("expected Media::Load");
        };
        assert_eq!(
            media.metadata,
            Some(Metadata::MusicTrack(Box::new(MusicTrackMetadata {
                album_name: Some("Wish You Were Here".to_owned()),
                title: Some("Wish You Were Here".to_owned()),
                artist: Some("Pink Floyd".to_owned()),
                images: Some(vec![Image {
                    url: "http://10.0.0.2:8010/art.jpg".to_owned(),
                }]),
                ..Default::default()
            })))
        );
    }

    #[test]
    fn tv_show_accepts_deprecated_field_aliases() {
        let legacy = r#"{
            "metadataType": 2,
            "seriesTitle": "Show",
            "episodeTitle": "Legacy Title",
            "seasonNumber": 3,
            "episodeNumber": 9
        }"#;
        assert_eq!(
            serde_json::from_str::<Metadata>(legacy).unwrap(),
            Metadata::TvShow(Box::new(TvShowMetadata {
                series_title: Some("Show".to_owned()),
                title: Some("Legacy Title".to_owned()),
                season: Some(3),
                episode: Some(9),
                ..Default::default()
            }))
        );

        let canonical_wins = r#"{
            "metadataType": 2,
            "title": "Canonical Title",
            "episodeTitle": "Legacy Title",
            "season": 4,
            "seasonNumber": 3,
            "episode": 10,
            "episodeNumber": 9
        }"#;
        assert_eq!(
            serde_json::from_str::<Metadata>(canonical_wins).unwrap(),
            Metadata::TvShow(Box::new(TvShowMetadata {
                title: Some("Canonical Title".to_owned()),
                season: Some(4),
                episode: Some(10),
                ..Default::default()
            }))
        );
    }

    #[test]
    fn load_accepts_unknown_metadata_type_and_extra_fields() {
        // AudiobookChapter (type 5) and User (type 100) preserve type and fields verbatim.
        for (expected_type, load) in [
            (
                5u64,
                r#"{"type":"LOAD","requestId":2,"media":{"contentId":"http://10.0.0.2/book.m4b","streamType":"BUFFERED","contentType":"audio/mp4","metadata":{"metadataType":5,"bookTitle":"Dune","chapterTitle":"Chapter 1","chapterNumber":1}}}"#,
            ),
            (
                100u64,
                r#"{"type":"LOAD","requestId":3,"media":{"contentId":"http://10.0.0.2/custom.mp4","streamType":"BUFFERED","contentType":"video/mp4","metadata":{"metadataType":100,"customField":"value","nested":{"k":42}}}}"#,
            ),
        ] {
            let namespaces::Media::Load { media, .. } = serde_json::from_str(load).unwrap() else {
                panic!("expected Media::Load");
            };
            let meta = media.metadata.expect("metadata must be present");
            match &meta {
                Metadata::Other {
                    metadata_type,
                    fields,
                } => {
                    assert_eq!(*metadata_type, expected_type);
                    assert!(!fields.contains_key("metadataType"));
                    assert!(!fields.is_empty());
                }
                other => panic!("expected Metadata::Other, got {other:?}"),
            }
            let encoded = serde_json::to_string(&meta).unwrap();
            assert_eq!(serde_json::from_str::<Metadata>(&encoded).unwrap(), meta);
        }

        // Metadata::Other always serializes its own `metadata_type` even if `fields`
        // contains a stale `metadataType` key.
        let mut stale_fields = serde_json::Map::new();
        stale_fields.insert("metadataType".to_owned(), json!(0u64));
        stale_fields.insert("custom".to_owned(), json!("ok"));
        let other = Metadata::Other {
            metadata_type: 100,
            fields: stale_fields,
        };
        let other_json: Value =
            serde_json::from_str(&serde_json::to_string(&other).unwrap()).unwrap();
        assert_eq!(other_json["metadataType"], json!(100));
        assert_eq!(other_json["custom"], json!("ok"));

        // Explicit null optional fields on Generic (e.g., from older FCast senders) still parse.
        let generic_with_nulls =
            r#"{"metadataType":0,"title":null,"subtitle":null,"images":null,"releaseDate":null}"#;
        assert_eq!(
            serde_json::from_str::<Metadata>(generic_with_nulls).unwrap(),
            Metadata::Generic {
                title: None,
                subtitle: None,
                images: None,
                release_date: None,
            }
        );

        // Standard typed variants tolerate extra/deprecated and explicit null fields.
        let movie_with_extras = r#"{
            "type": "LOAD",
            "requestId": 4,
            "media": {
                "contentId": "http://10.0.0.2/movie.mp4",
                "streamType": "BUFFERED",
                "contentType": "video/mp4",
                "metadata": {
                    "metadataType": 1,
                    "title": "Film",
                    "subtitle": null,
                    "studio": "Studio",
                    "images": null,
                    "releaseDate": null,
                    "releaseYear": 2024,
                    "contentRating": "PG-13",
                    "extraFlag": true
                }
            }
        }"#;
        let namespaces::Media::Load { media, .. } =
            serde_json::from_str(movie_with_extras).unwrap()
        else {
            panic!("expected Media::Load");
        };
        assert_eq!(
            media.metadata,
            Some(Metadata::Movie(Box::new(MovieMetadata {
                title: Some("Film".to_owned()),
                studio: Some("Studio".to_owned()),
                ..Default::default()
            })))
        );
    }

    #[test]
    fn metadata_rejects_invalid_type_images_and_non_finite_coordinates() {
        assert!(serde_json::from_str::<Metadata>(r#"{}"#).is_err());
        assert!(serde_json::from_str::<Metadata>(r#"{"metadataType":"MOVIE"}"#).is_err());
        assert!(serde_json::from_str::<Metadata>(r#"{"metadataType":-1}"#).is_err());
        assert!(serde_json::from_str::<Metadata>(r#"{"metadataType":null}"#).is_err());
        assert!(
            serde_json::from_str::<Metadata>(r#"{"metadataType":3,"images":[{"width":100}]}"#)
                .is_err()
        );

        let non_finite_photo = Metadata::Photo(Box::new(PhotoMetadata {
            latitude: Some(f64::NAN),
            longitude: Some(f64::INFINITY),
            ..Default::default()
        }));
        assert!(serde_json::to_string(&non_finite_photo).is_err());
    }
}
