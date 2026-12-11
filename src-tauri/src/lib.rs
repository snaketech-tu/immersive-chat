//! Immersive Chat: Twitch, YouTube, Kick, CHZZK, SOOP, Bilibili and Discord chat as an overlay over the game that screen
//! capture can't see, plus a quick reply box that hands the focus back to the game.

pub mod app;
pub mod demo;
pub mod emoji;
pub mod filters;
pub mod focus;
pub mod hotkeys;
pub mod http;
pub mod hub;
pub mod i18n;
pub mod ipc;
pub mod pages;
pub mod placement;
pub mod irc;
pub mod links;
pub mod logbuf;
pub mod model;
pub mod platforms;
pub mod power;
pub mod secret;
pub mod settings;
pub mod snap;
pub mod sound;
pub mod text;
pub mod themes;
pub mod twitch;
pub mod updates;
pub mod viewers;
pub mod windows;
pub mod ws;
pub mod ytweb;

pub use app::run;
