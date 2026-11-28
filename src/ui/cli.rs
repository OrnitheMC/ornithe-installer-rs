use std::{collections::HashMap, path::PathBuf};

use clap::{ArgMatches, Command, arg, command, value_parser};
#[cfg(not(target_arch = "wasm32"))]
use indicatif::{ProgressBar, ProgressStyle};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use crate::{
    errors::InstallerError,
    net::{
        GameSide,
        manifest::MinecraftVersion,
        meta::{GameVersion, IntermediaryVersion, LoaderType, LoaderVersion},
    },
};

#[derive(PartialEq, Eq)]
enum InstallationResult {
    Installed,
    NotInstalled,
}

pub async fn run() {
    let command = command!()
        .arg_required_else_help(true)
        .name("Ornithe Installer")
        .after_help("Additional arguments are available for subcommands. See their help pages for details.")
        .subcommand(
            add_arguments(Command::new("client")
                .about("Client installation for the official launcher")
                .long_flag("client")
                .arg(
                    arg!(-d --dir <DIR> "Installation directory")
                        .default_value(super::dot_minecraft_location())
                        .value_parser(value_parser!(PathBuf)),
                )
                .arg(
                    arg!(-p --"generate-profile" <VALUE> "Whether to generate a launch profile")
                    .default_value("true")
                        .value_parser(value_parser!(bool)),
                )),
        )
        .subcommand(
            add_arguments(Command::new("prism")
                .long_flag("prism")
                .alias("mmc")
                .long_flag_alias("mmc")
                .about("Generate an instance for PrismLauncher")
                .arg(
                    arg!(-d --dir <DIR> "Output directory")
                        .default_value(super::current_location())
                        .value_parser(value_parser!(PathBuf)),
                )
                .arg(arg!(-z --"generate-zip" <VALUE> "Whether to generate an instance zip instead of installing an instance into the directory")
                    .default_value("true").value_parser(value_parser!(bool)))
                .arg(arg!(-c --"copy-profile-path" <VALUE> "Whether to copy the path of the generated profile to the clipboard")
                    .default_value("false").value_parser(value_parser!(bool))
            .value_parser(value_parser!(bool)))),
        )
        .subcommand(
            add_arguments(Command::new("server")
                .about("Server installation")
                .long_flag("server")
                .arg(
                    arg!(-d --dir <DIR> "Installation directory")
                        .default_value(super::server_location())
                        .value_parser(value_parser!(PathBuf)),
                )
                .arg(arg!(--"download-minecraft" <VALUE> "Whether to download the minecraft server jar")
                    .visible_alias("download-server")
                    .visible_alias("download")
                    .default_value("true").value_parser(value_parser!(bool))
                )
                .subcommand(Command::new("run").about("Install and run the server")
                    .arg(arg!(--args <ARGS> "Java arguments to pass to the server (before the server jar)"))
                    .arg(arg!(--java <PATH> "The java binary to use to run the server").value_parser(value_parser!(PathBuf))
                )),
        ))
        .subcommand(
            add_gen_argument(Command::new("game-versions"))
            .alias("minecraft-versions")
            .long_flag("list-game-versions")
            .long_flag_alias("list-minecraft-versions")
                .about("List supported game versions.")
                .arg(arg!(-s --"show-snapshots" "Include snapshot versions"))
                .arg(arg!(--"show-historical" "Include historical versions")),
        )
        .subcommand(
            add_gen_argument(Command::new("loader-versions")
            .long_flag("list-loader-versions")
            .about("List available loader versions.")
                .arg(arg!(-b --"show-betas" "Include beta versions"))
                .arg(arg!(--"loader-type" <TYPE> "Loader type to use")
                .default_value("fabric")
                .ignore_case(true)
                .value_parser(["fabric", "quilt"]))),
        )
        .subcommand(Command::new("intermediary-generations")
        .long_flag("intermediary-generations")
        .about("List the latest & stable intermediary (Calamus) generations")
    );

    #[cfg(target_arch = "wasm32")]
    {
        let window = web_sys::window().expect("Window not available");
        let document = window.document().expect("Document not available");
        let location = web_sys::window().expect("Window not available").location();
        let query = location.search().unwrap_or(String::new());
        let query_presplit = format!("--{}", query[1..].replace("&", " --").replace("=", " "));
        let query_cleaned = query_presplit.trim().split(" ").collect::<Vec<&str>>();
        let res = command
            .no_binary_name(true)
            .bin_name("ornithe-installer-rs")
            .color(clap::ColorChoice::Never)
            .try_get_matches_from(query_cleaned);
        let loading_text = document.get_element_by_id("loading_text").unwrap();
        let _ = loading_text.insert_adjacent_html(
            "afterend",
            "<i style=\"font-size: 16px;\" id=\"status_notes\"></i>",
        );

        match res {
            Ok(res) => match parse(res).await {
                Ok(r) => {
                    if r == InstallationResult::Installed {
                        log::info!("Installation complete!
                            Ornithe has been successfully installed.
                            Most mods require that you also download the Ornithe Standard Libraries mod and place it in your mods folder.
                            You can find it at {}.", crate::OSL_MODRINTH_URL);
                        loading_text.set_inner_html(&format!(
                            "<h3>Installation complete!</h3>
                            <p>
                            Ornithe has been successfully installed.
                            <br>
                            Most mods require that you also download the Ornithe Standard Libraries mod and place it in your mods folder.
                            <br>
                            You can find it at <a href=\"{}\">{}</a>
                            </p>",
                            crate::OSL_MODRINTH_URL,
                            crate::OSL_MODRINTH_URL));
                    }
                }
                Err(e) => {
                    log::warn!("Error while running Ornithe Installer CLI: {}", &e.0);
                    loading_text.set_inner_html(&format!(
                        "<h3>Encountered error:</h3><p style=\"overflow: scroll;\">{}</p>",
                        &e.0
                    ));
                }
            },
            Err(error) => {
                if error.use_stderr() {
                    log::error!("{}", error.render());
                } else {
                    log::info!("{}", error.render());
                }
            }
        };
    }

    #[cfg(not(target_arch = "wasm32"))]
    match parse(command.get_matches()).await {
        Ok(r) => {
            if r == InstallationResult::Installed {
                println!("Installation complete!");
                println!("Ornithe has been successfully installed.");
                println!(
                    "Most mods require that you also download the Ornithe Standard Libraries mod and place it in your mods folder."
                );
                println!("You can find it at {}", crate::OSL_MODRINTH_URL);
            }
        }
        Err(e) => {
            println!("Error while running Ornithe Installer CLI: {}", &e.0);
        }
    }
}

async fn parse(matches: ArgMatches) -> Result<InstallationResult, InstallerError> {
    if matches
        .subcommand_matches("intermediary-generations")
        .is_some()
    {
        let generations = crate::net::meta::fetch_intermediary_generations().await?;
        let line1 = format!("Latest Generation: {}", generations.latest);
        let line2 = format!("Stable Generation: {}", generations.stable);
        #[cfg(not(target_arch = "wasm32"))]
        {
            println!("{}", line1);
            println!("{}", line2);
        }
        #[cfg(target_arch = "wasm32")]
        {
            log::info!("{}", line1);
            log::info!("{}", line2);
        }
        return Ok(InstallationResult::NotInstalled);
    }
    if let Some(matches) = matches.subcommand_matches("loader-versions") {
        let generation = matches.get_one::<u32>("gen").copied();
        if let Some(g) = generation {
            print_note_intermediary_generation(g);
        }
        let versions = crate::net::meta::fetch_loader_versions(&generation).await?;
        let loader_type = get_loader_type(matches)?;
        let betas = matches.get_flag("show-betas");

        let mut out = String::new();
        for version in versions.get(&loader_type).unwrap() {
            if betas || version.is_stable() {
                out += &(version.version.clone() + " ");
            }
        }
        let line1 = format!(
            "Latest {} Loader version: {}",
            loader_type.get_localized_name(),
            versions
                .get(&loader_type)
                .and_then(|list| list.first())
                .map(|v| v.version.clone())
                .unwrap_or("<not available>".to_owned())
        );
        let line2 = format!(
            "Available {} Loader versions:",
            loader_type.get_localized_name()
        );
        #[cfg(not(target_arch = "wasm32"))]
        {
            println!("{}", line1);
            println!("{}", line2);
            println!("{}", out);
        }
        #[cfg(target_arch = "wasm32")]
        {
            log::info!("{}", line1);
            log::info!("{}", line2);
            log::info!("{}", out);
        }

        return Ok(InstallationResult::NotInstalled);
    }

    if let Some(matches) = matches.subcommand_matches("game-versions") {
        let mut out = String::new();
        let snapshots = matches.get_flag("show-snapshots");
        let historical = matches.get_flag("show-historical");
        let info = get_minecraft_information(matches).await?;
        for version in info.available_minecraft_versions {
            let mut displayed = if snapshots && historical {
                true
            } else {
                version.is_release()
            };
            if !displayed && snapshots {
                displayed |= version.is_snapshot();
            }
            if !displayed && historical {
                displayed |= version.is_historical();
            }
            if displayed {
                out += &(version.id.clone() + " ");
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            println!("Available Minecraft versions:\n");
            println!("{}", out);
        }
        #[cfg(target_arch = "wasm32")]
        {
            log::info!("Available Minecraft versions:\n");
            log::info!("{}", out);
        }
        return Ok(InstallationResult::NotInstalled);
    }

    let (send, mut recv) = unbounded_channel();

    #[cfg(target_arch = "wasm32")]
    {
        let fut = do_install(send, matches);

        let mut pinned = std::pin::pin!(fut);
        let window = web_sys::window().expect("Window not available");
        let document = window.document().expect("Document not available");
        let loading_status = document.get_element_by_id("loading_status").unwrap();
        loading_status.set_inner_html("<p id=\"cli_status_progress\"></p><p id=\"cli_status_message\">Starting Installation</p>");
        let status_progress = document.get_element_by_id("cli_status_progress").unwrap();
        let status_message = document.get_element_by_id("cli_status_message").unwrap();
        loop {
            tokio::select! {
            biased;
                Some((progress, status)) = recv.recv() => {
                    log::info!("{} - {}", (progress * 100.0) as i32, status);
                    status_progress.set_inner_html(&format!("{}%", (progress * 100.0) as i32));
                    if !status.is_empty() {
                         status_message.set_inner_html(&status);
                    }

                }
                res = pinned.as_mut() => {
                        return res;
                    },

            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let fut = tokio::spawn(do_install(send, matches));
        let pb = ProgressBar::new(100).with_style(
            ProgressStyle::with_template("[{wide_bar:.green/cyan}] [{percent}%] ")
                .unwrap()
                .progress_chars("#>-"),
        );
        pb.enable_steady_tick(std::time::Duration::from_millis(100));
        pb.set_position(0);

        while !fut.is_finished() || !recv.is_empty() {
            if let Ok((prog, msg)) = recv.try_recv() {
                if !msg.is_empty() {
                    pb.println(msg);
                }
                pb.set_position((prog * 100.0) as u64);
            }
        }
        pb.finish_and_clear();
        fut.await.unwrap()
    }
}

#[cfg(target_arch = "wasm32")]
fn add_status_note(note: &str) {
    log::info!("{}", note);
    let window = web_sys::window().expect("Window not available");
    let document = window.document().expect("Document not available");
    let status_notes = document.get_element_by_id("status_notes").unwrap();
    let _ = status_notes.insert_adjacent_html("beforeend", &format!("{}<br>", note));
}

#[cfg(target_arch = "wasm32")]
fn print_note_server_extraction() {
    add_status_note("Make sure to fully extract the zip bundle before starting your server!");
}

fn print_note_intermediary_generation(generation: u32) {
    #[cfg(target_arch = "wasm32")]
    add_status_note(&format!("Using Intermediary Generation: {generation}"));
    #[cfg(not(target_arch = "wasm32"))]
    println!("Using Intermediary Generation: {generation}");
}

fn print_note_excluding_flap(_sender: &UnboundedSender<(f32, String)>) {
    #[cfg(target_arch = "wasm32")]
    add_status_note("Not installing Flap.");
    #[cfg(not(target_arch = "wasm32"))]
    let _ = _sender.send((0.0, "Not installing Flap.".to_owned()));
}

async fn do_install(
    send: UnboundedSender<(f32, String)>,
    matches: ArgMatches,
) -> Result<InstallationResult, InstallerError> {
    if let Some(matches) = matches.subcommand_matches("client") {
        let (minecraft_version, intermediary, info) =
            get_minecraft_version(matches, GameSide::Client).await?;
        let loader_type = get_loader_type(matches)?;
        let all_loader_versions =
            crate::net::meta::fetch_loader_versions(&info.calamus_generation).await?;
        let loader_versions = all_loader_versions.get(&loader_type).unwrap();
        let loader_version = get_loader_version(matches, loader_versions)?;
        let location = matches.get_one::<PathBuf>("dir").unwrap().clone();
        let create_profile = matches.get_flag("generate-profile");
        #[cfg(not(target_arch = "wasm32"))]
        if !create_profile {
            let _ = send.send((0.0, "Not generating profile entry.".to_owned()));
        }
        let exclude_flap = matches.get_flag("exclude-flap");
        if exclude_flap {
            print_note_excluding_flap(&send);
        }
        crate::actions::client::install(
            send,
            minecraft_version,
            intermediary,
            loader_type,
            loader_version,
            info.calamus_generation,
            location,
            create_profile,
            !exclude_flap,
        )
        .await?;
        return Ok(InstallationResult::Installed);
    }

    if let Some(matches) = matches.subcommand_matches("server") {
        #[cfg(target_arch = "wasm32")]
        print_note_server_extraction();
        let (minecraft_version, intermediary, info) =
            get_minecraft_version(matches, GameSide::Server).await?;

        let loader_type = get_loader_type(matches)?;
        let all_loader_versions =
            crate::net::meta::fetch_loader_versions(&info.calamus_generation).await?;
        let loader_versions = all_loader_versions.get(&loader_type).unwrap();
        let loader_version = get_loader_version(matches, loader_versions)?;
        let location = matches.get_one::<PathBuf>("dir").unwrap().clone();
        let exclude_flap = matches.get_flag("exclude-flap");
        if exclude_flap {
            print_note_excluding_flap(&send);
        }
        if let Some(matches) = matches.subcommand_matches("run") {
            let java = matches.get_one::<PathBuf>("java");
            let run_args = matches.get_one::<String>("args");
            let installed = crate::actions::server::install_and_run(
                send,
                minecraft_version,
                intermediary,
                loader_type,
                loader_version,
                info.calamus_generation,
                location,
                !exclude_flap,
                java,
                run_args.map(|s| s.split(" ")),
            )
            .await?;
            return Ok(match installed {
                true => InstallationResult::Installed,
                false => InstallationResult::NotInstalled,
            });
        }
        crate::actions::server::install(
            send,
            minecraft_version,
            intermediary,
            loader_type,
            loader_version,
            info.calamus_generation,
            location,
            *matches.get_one::<bool>("download-minecraft").unwrap(),
            !exclude_flap,
        )
        .await?;
        return Ok(InstallationResult::Installed);
    }

    if let Some(matches) = matches.subcommand_matches("prism") {
        let (minecraft_version, intermediary, info) =
            get_minecraft_version(matches, GameSide::Client).await?;
        let loader_type = get_loader_type(matches)?;
        let all_loader_versions =
            crate::net::meta::fetch_loader_versions(&info.calamus_generation).await?;
        let loader_versions = all_loader_versions.get(&loader_type).unwrap();
        let loader_version = get_loader_version(matches, loader_versions)?;
        let output_dir = matches.get_one::<PathBuf>("dir").unwrap().clone();
        let mut copy_profile_path = *matches.get_one::<bool>("copy-profile-path").unwrap();
        if cfg!(target_arch = "wasm32") && copy_profile_path {
            copy_profile_path = false;
            log::info!("Ignoring 'copy-profile-path' option as it is of no value!")
        }
        let generate_zip = *matches.get_one::<bool>("generate-zip").unwrap();
        let exclude_flap = matches.get_flag("exclude-flap");
        if exclude_flap {
            print_note_excluding_flap(&send);
        }
        crate::actions::prism_pack::install(
            send,
            minecraft_version,
            intermediary,
            loader_type,
            loader_version,
            output_dir,
            copy_profile_path,
            generate_zip,
            info.calamus_generation,
            !exclude_flap,
        )
        .await?;
        return Ok(InstallationResult::Installed);
    }

    Ok(InstallationResult::NotInstalled)
}

async fn get_minecraft_information(
    matches: &ArgMatches,
) -> Result<MinecraftInformation, InstallerError> {
    let generation = matches.get_one::<u32>("gen").copied();
    if let Some(g) = generation {
        print_note_intermediary_generation(g);
    }
    let minecraft_versions = crate::net::manifest::fetch_versions(&generation).await?;
    let intermediary_versions = crate::net::meta::fetch_intermediary_versions(&generation).await?;
    let meta_game_versions = crate::net::meta::fetch_game_versions(&generation).await?;
    let mut meta_versions_map = HashMap::with_capacity(meta_game_versions.len());
    for ele in meta_game_versions {
        meta_versions_map.insert(ele.version.clone(), ele);
    }

    let mut available_minecraft_versions = Vec::new();

    for version in minecraft_versions.versions {
        if meta_versions_map.contains_key(&version.id) {
            available_minecraft_versions.push(version);
        }
    }
    Ok(MinecraftInformation {
        intermediary_versions,
        available_minecraft_versions,
        meta_game_versions: meta_versions_map,
        calamus_generation: generation,
    })
}

struct MinecraftInformation {
    intermediary_versions: HashMap<String, IntermediaryVersion>,
    available_minecraft_versions: Vec<MinecraftVersion>,
    meta_game_versions: HashMap<String, GameVersion>,
    calamus_generation: Option<u32>,
}

async fn get_minecraft_version(
    matches: &ArgMatches,
    side: GameSide,
) -> Result<
    (
        MinecraftVersion,
        Option<IntermediaryVersion>,
        MinecraftInformation,
    ),
    InstallerError,
> {
    let info = get_minecraft_information(matches).await?;
    let minecraft_version_arg = matches.get_one::<String>("minecraft-version").unwrap();

    let intermediary_versions = &info.intermediary_versions;
    for version in &info.available_minecraft_versions {
        if version.id == *minecraft_version_arg {
            let intermediary = intermediary_versions
                .get(&version.id)
                .or_else(|| intermediary_versions.get(&(version.id.to_owned() + "-" + side.id())));
            if let Some(int) = intermediary {
                return Ok((version.clone(), Some(int.clone()), info));
            } else if !intermediary_versions.contains_key(&version.id)
                && intermediary_versions
                    .contains_key(&(version.id.to_owned() + "-" + side.other_side().id()))
            {
                return Err(InstallerError(
                    "Cannot install ".to_owned()
                        + minecraft_version_arg
                        + " for the "
                        + side.id()
                        + "! This version is "
                        + side.other_side().id()
                        + "-only!",
                ));
            } else if info.meta_game_versions.contains_key(&version.id) {
                return Ok((version.clone(), None, info));
            }
        }
    }
    Err(InstallerError(
        "Could not find Minecraft version ".to_owned()
            + minecraft_version_arg
            + " among supported versions!",
    ))
}

fn get_loader_type(matches: &ArgMatches) -> Result<LoaderType, InstallerError> {
    Ok(
        match matches.get_one::<String>("loader-type").unwrap().as_str() {
            "quilt" => crate::net::meta::LoaderType::Quilt,
            "fabric" => crate::net::meta::LoaderType::Fabric,
            &_ => {
                return Err(InstallerError("Unsupported loader type!".to_owned()));
            }
        },
    )
}

fn get_loader_version(
    matches: &ArgMatches,
    versions: &Vec<LoaderVersion>,
) -> Result<LoaderVersion, InstallerError> {
    let arg = matches.get_one::<String>("loader-version").unwrap();

    if *arg == "latest" {
        return versions.first().cloned().ok_or(InstallerError(
            "Failed to find loader version in list".to_owned(),
        ));
    }

    for version in versions {
        if version.version == *arg {
            return Ok(version.clone());
        }
    }

    Err(InstallerError(
        "Could not find loader version: ".to_owned() + arg,
    ))
}

fn add_arguments(command: Command) -> Command {
    add_gen_argument(command)
        .arg(arg!(-m --"minecraft-version" <VERSION> "Minecraft version to use").required(true))
        .arg(
            arg!(--"loader-type" <TYPE> "Loader type to use")
                .default_value("fabric")
                .ignore_case(true)
                .value_parser(["fabric", "quilt"]),
        )
        .arg(arg!(--"loader-version" <VERSION> "Loader version to use").default_value("latest"))
        .arg(arg!(--"exclude-flap" "Do not include Flap (Cross-Intermediary Remapper)"))
}

fn add_gen_argument(command: Command) -> Command {
    command.arg(
        arg!(--gen <GENERATION> "The Intermediary Generation (Calamus)")
            .value_parser(value_parser!(u32))
            .alias("generation"),
    )
}
