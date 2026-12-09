//! System routes
//!
//! Routes for the bandwidth limit, settings (with the configuration assistant), folder rules, statistics, history, the status summary, sign-in, the
//! doctor, the Library check, event hooks, Lua plugins, What's new, Tailscale, the listen addresses, the Logs page, the DLNA media server, the update checker, crash reports and usage stats

pub mod assistant;
pub mod auth;
pub mod bandwidth;
pub mod crash;
pub mod doctor;
pub mod download_folder;
pub mod history;
pub mod hooks;
pub mod library;
pub mod logs;
pub mod media_server;
pub mod network;
pub mod organise;
pub mod plugins;
pub mod profile;
pub mod providers;
pub mod rules;
pub mod search;
pub mod settings;
pub mod signin;
pub mod stats;
pub mod status;
pub mod subtitles;
pub mod tailscale;
pub mod translation;
pub mod ui_events;
pub mod update;
pub mod usage_stats;
pub mod verify;
pub mod whats_new;
pub mod workbench;
