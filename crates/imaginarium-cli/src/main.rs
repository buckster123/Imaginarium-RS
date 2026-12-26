//! Imaginarium CLI — `imaginarium`

mod cli_types;
mod cmd_forge;
mod cmd_media;
mod cmd_ops;
mod cmd_video_forge;
mod cmd_visual;

use anyhow::Result;
use clap::Parser;
use imaginarium_core::config::Config;
use imaginarium_core::estimate;
use imaginarium_core::models::{self, ModelId};
use imaginarium_core::{DEFAULT_BIND, PRODUCT, VERSION};

use cli_types::*;

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    init_tracing(&cli.log_level);

    match cli.command {
        Commands::Version => {
            println!("{PRODUCT} v{VERSION}");
            println!("bin=imaginarium  default_bind={DEFAULT_BIND}");
        }
        Commands::Models { license_tier, json } => {
            let tier = match license_tier
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
            {
                Some(s) => Some(imaginarium_core::LicenseTier::parse(s)?),
                None => None,
            };
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &imaginarium_core::client::models_table_json_filtered(tier)
                    )?
                );
            } else {
                println!("{PRODUCT} models\n");
                let list: Vec<&models::ModelInfo> = match tier {
                    Some(t) => models::catalog_for_license_tier(t),
                    None => models::catalog().iter().collect(),
                };
                for m in list {
                    println!(
                        "  {}  [{}/{}/{}]\n    {}\n    ≈ ${:.3} / {}\n",
                        m.id,
                        m.provider,
                        m.kind,
                        m.license_tier,
                        m.notes,
                        m.approx_usd_unit,
                        m.unit
                    );
                }
            }
        }
        Commands::Config(ref cmd) => match cmd {
            ConfigCmd::Init => {
                let path = Config::init_file_with_overrides(
                    cli.config.as_deref(),
                    cli.data_home.as_deref(),
                )?;
                println!("config ready: {}", path.display());
            }
            ConfigCmd::Path => {
                println!("{}", imaginarium_core::paths::config_path()?.display());
            }
            ConfigCmd::Show => {
                let cfg = load_cfg(&cli)?;
                println!("config_path: {}", cfg.config_path.display());
                println!("data_home:   {}", cfg.data_home.display());
                println!("library:     {}", cfg.library_dir().display());
                println!("db:          {}", cfg.db_path().display());
                println!("base_url:    {}", cfg.base_url());
                println!("bind:        {}", cfg.server.bind);
                println!("storage:     {}", cfg.storage.profile);
                println!("auto_download: {}", cfg.storage.auto_download);
                let key_state = match cfg.resolve_api_key() {
                    Ok(k) => format!("set ({} chars)", k.len()),
                    Err(_) => "missing".into(),
                };
                let google_key_state = match cfg.resolve_google_api_key() {
                    Ok(k) => format!("set ({} chars)", k.len()),
                    Err(_) => "missing".into(),
                };
                println!("xai_api_key:    {key_state}");
                println!("google_api_key: {google_key_state}");
                println!("google_base:    {}", cfg.google_base_url());
            }
        },
        Commands::Estimate { kind } => match kind {
            EstimateCmd::Image {
                model,
                n,
                resolution,
            } => {
                let m = ModelId::parse(&model)?;
                print_estimate(&estimate::estimate_image_with_resolution(
                    m,
                    n,
                    resolution.as_deref(),
                ));
            }
            EstimateCmd::Video {
                model,
                duration,
                resolution,
            } => {
                let m = models::parse_model_selector(Some(&model))?.unwrap_or(ModelId::Video15);
                print_estimate(&estimate::estimate_video(
                    m,
                    duration,
                    resolution.as_deref(),
                ));
            }
            EstimateCmd::Music { model, duration, n } => {
                let m =
                    models::parse_model_selector(Some(&model))?.unwrap_or(ModelId::MinimaxMusic3);
                print_estimate(&estimate::estimate_open_audio(m, f64::from(duration), n));
            }
            EstimateCmd::Sfx { model, duration, n } => {
                let m = models::parse_model_selector(Some(&model))?
                    .unwrap_or(ModelId::StableAudio3SmallSfx);
                print_estimate(&estimate::estimate_open_audio(m, f64::from(duration), n));
            }
            EstimateCmd::Speech { model, chars } => {
                let m = models::parse_model_selector(Some(&model))?
                    .unwrap_or(ModelId::Gemini38FlashTts);
                print_estimate(&estimate::estimate_speech(m, chars));
            }
        },
        Commands::Image(_) | Commands::Video(_) | Commands::Audio(_) => {
            cmd_media::dispatch_media(&cli).await?;
        }
        Commands::Visual(_) => {
            cmd_visual::dispatch_visual(&cli).await?;
        }
        Commands::VideoForge(_) => {
            cmd_video_forge::dispatch_video_forge(&cli).await?;
        }
        Commands::Forge(_) => {
            cmd_forge::dispatch_forge(&cli).await?;
        }
        Commands::Craft(_)
        | Commands::Jobs(_)
        | Commands::Library(_)
        | Commands::Token(_)
        | Commands::Mcp { .. }
        | Commands::Blender(_)
        | Commands::Svg(_)
        | Commands::Review(_) => {
            cmd_ops::dispatch_ops(&cli).await?;
        }
        Commands::Serve {
            ref bind,
            allow_localhost_no_auth,
            allow_lan_review_no_auth,
        } => {
            let cfg = load_cfg(&cli)?;
            imaginarium_server::serve_from_config(
                cfg,
                Some(bind.clone()),
                allow_localhost_no_auth,
                allow_lan_review_no_auth,
            )
            .await?;
        }
        Commands::InternalPluginWorker { ref action } => match action {
            PluginWorkerCmd::Probe { path } => {
                let descs = imaginarium_core::audio_clap::probe_bundle_in_process(path)?;
                println!("{}", serde_json::to_string(&descs)?);
            }
            PluginWorkerCmd::Inspect {
                path,
                plugin_id,
                search,
                offset,
                limit,
            } => {
                let res = imaginarium_core::audio_clap::inspect_plugin_in_process(
                    path,
                    plugin_id,
                    search.as_deref(),
                    *offset,
                    *limit,
                )?;
                println!("{}", serde_json::to_string(&res)?);
            }
        },
    }

    Ok(())
}
