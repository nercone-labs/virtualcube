use base64::Engine as _;
use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use serde_json::{Value, json};
use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use vcube_api::client::{Client, ClientError};
use vcube_api::config::{DiskBus, DiskFormat, GuestOs, VmConfig};
use vcube_api::protocol::*;

#[derive(Parser)]
#[command(name = "vcube", version, about = "Run and manage VirtualCUBE's virtual machines", propagate_version = true)]
#[command(after_help = "A machine is named by its name, its ID, or the start of its ID.\nThe engine (vcubed) is started when it is not running.")]
struct Cli {
    /// Print machine-readable JSON instead of text
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List the machines
    #[command(visible_alias = "ls")]
    List,
    /// Show everything about a machine
    #[command(visible_alias = "info")]
    Show { vm: String },
    /// Create a machine
    Create(CreateArgs),
    /// Start machines
    Start {
        #[arg(required = true)]
        vms: Vec<String>,
        /// Open the window on the machine's screen once it runs
        #[arg(long)]
        view: bool,
    },
    /// Shut machines down (or with --force, turn them off at once)
    Stop {
        #[arg(required = true)]
        vms: Vec<String>,
        /// Turn off at once, like pulling the plug
        #[arg(short, long)]
        force: bool,
        /// Wait until it has stopped (turning it off after --timeout)
        #[arg(short, long)]
        wait: bool,
        /// Seconds to wait for the guest to shut down
        #[arg(long)]
        timeout: Option<u64>,
    },
    /// Restart the guest (through its agent, else a reset)
    Reboot { vm: String },
    /// Reset the machine at once, like its reset button
    Reset { vm: String },
    /// Pause a running machine
    Pause { vm: String },
    /// Resume a paused machine
    Resume { vm: String },
    /// Delete a machine and its disks
    #[command(visible_alias = "rm")]
    Delete {
        vm: String,
        /// Do not ask
        #[arg(short, long)]
        yes: bool,
    },
    /// Copy a stopped machine
    Clone {
        vm: String,
        /// The copy's name
        #[arg(long)]
        name: Option<String>,
        /// Make the copy's disks images on top of the original's (fast, small; the original's
        /// disks must then stay as they are)
        #[arg(long)]
        linked: bool,
    },
    /// Add a machine from a directory with a vm.toml (copied, with a new ID)
    Import { dir: PathBuf },
    /// Rename a machine
    Rename { vm: String, name: String },
    /// Edit a machine's configuration in $EDITOR
    Edit { vm: String },
    /// Read or change one setting: `vcube config VM cpu.vcpus 8`
    Config {
        vm: String,
        /// A dotted key (`memory.size_mib`, `gpu.mode`…); none prints the whole configuration
        key: Option<String>,
        /// The new value (JSON, or plain text for strings)
        value: Option<String>,
    },
    /// Disks of a machine
    #[command(subcommand)]
    Disk(DiskCommand),
    /// Put an ISO in a machine's CD drive, or eject it
    Cd {
        vm: String,
        /// The ISO; none ejects
        iso: Option<PathBuf>,
        /// The drive, from 0; one past the last adds a drive
        #[arg(long, default_value_t = 0)]
        drive: usize,
    },
    /// Plug host USB devices into running machines
    #[command(subcommand)]
    Usb(UsbCommand),
    /// Snapshots of a stopped machine's disks
    #[command(subcommand, visible_alias = "snap")]
    Snapshot(SnapshotCommand),
    /// Press keys together: `vcube keys VM ctrl+alt+delete`
    Keys { vm: String, combo: String },
    /// Type text into the guest (US keyboard layout)
    Type { vm: String, text: String },
    /// Save the machine's screen as a PNG
    Screenshot {
        vm: String,
        /// The file; `VM-screenshot.png` by default
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Show QEMU's log of a machine
    Log {
        vm: String,
        #[arg(short = 'n', long, default_value_t = 100)]
        lines: usize,
    },
    /// Show the QEMU command line a machine would start with
    Cmdline { vm: String },
    /// Show the machine's screen in the window
    View { vm: String },
    /// Show or hide a machine's screen in a VR headset (OpenXR)
    Headset {
        vm: String,
        #[arg(value_enum)]
        state: OnOff,
    },
    /// Print events as they happen
    Watch,
    /// The host: what it can do, and fixes for what it lacks
    Host {
        #[command(subcommand)]
        command: Option<HostCommand>,
    },
    /// The engine
    #[command(subcommand)]
    Engine(EngineCommand),
    /// Print a shell completion script
    Completions { shell: clap_complete::Shell },
}

#[derive(Clone, Copy, ValueEnum)]
enum OnOff {
    On,
    Off,
}

#[derive(clap::Args)]
struct CreateArgs {
    name: String,
    /// The guest's system, which picks devices its installer has drivers for
    #[arg(long, value_enum, default_value_t = Os::Linux)]
    os: Os,
    /// Virtual CPUs (default: half the host's, 2 to 8)
    #[arg(long)]
    cpus: Option<u32>,
    /// Memory: 8G, 4096M (default: a quarter of the host's)
    #[arg(long)]
    memory: Option<String>,
    /// A new disk: 64G (none with 0)
    #[arg(long, default_value = "64G")]
    disk: String,
    #[arg(long, value_enum)]
    disk_bus: Option<Bus>,
    /// An existing disk image instead of a new disk
    #[arg(long, conflicts_with = "disk")]
    existing_disk: Option<PathBuf>,
    /// Copy the existing disk into the machine instead of using it where it is
    #[arg(long, requires = "existing_disk")]
    copy: bool,
    /// An installer ISO
    #[arg(long)]
    iso: Option<PathBuf>,
    /// Without Secure Boot, which Windows machines otherwise have: the Windows guest tools'
    /// driver is test-signed for now, and Windows loads it only with Secure Boot off
    #[arg(long)]
    no_secure_boot: bool,
    /// Start it at once
    #[arg(long)]
    start: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum Os {
    Linux,
    Windows,
    Other,
}

#[derive(Clone, Copy, ValueEnum)]
enum Bus {
    Virtio,
    Nvme,
    Sata,
}

#[derive(Subcommand)]
enum DiskCommand {
    /// List a machine's disks
    List { vm: String },
    /// Add a new disk (or an existing image) to a stopped machine
    Add {
        vm: String,
        /// The size: 32G
        #[arg(required_unless_present = "existing")]
        size: Option<String>,
        #[arg(long, conflicts_with = "size")]
        existing: Option<PathBuf>,
        #[arg(long, value_enum)]
        bus: Option<Bus>,
        /// raw instead of qcow2
        #[arg(long)]
        raw: bool,
    },
    /// Grow a disk (also while the machine runs; the guest then grows its partition)
    Resize { vm: String, index: usize, size: String },
    /// Remove a disk from a stopped machine
    Remove {
        vm: String,
        index: usize,
        /// Delete its image too (only an image in the machine's directory)
        #[arg(long)]
        delete: bool,
    },
}

#[derive(Subcommand)]
enum UsbCommand {
    /// The host's USB devices
    List,
    /// Plug a device (vvvv:pppp) into a running machine
    Attach { vm: String, device: String },
    /// Unplug it
    Detach { vm: String, device: String },
}

#[derive(Subcommand)]
enum SnapshotCommand {
    List {
        vm: String,
    },
    Create {
        vm: String,
        name: String,
    },
    /// Go back to a snapshot (what changed since is lost)
    Revert {
        vm: String,
        name: String,
        #[arg(short, long)]
        yes: bool,
    },
    Delete {
        vm: String,
        name: String,
    },
}

#[derive(Subcommand)]
enum HostCommand {
    /// What the host can do (the default)
    Info {
        /// Probe again instead of using what the engine found at start
        #[arg(long)]
        refresh: bool,
    },
    /// Install what the host lacks: the fixes named, or with --all, every one
    Fix {
        ids: Vec<String>,
        #[arg(long)]
        all: bool,
    },
    /// The host's devices: PCI, USB, cameras, GPUs, bridges
    Devices,
}

#[derive(Subcommand)]
enum EngineCommand {
    /// Whether the engine runs, and its version
    Status,
    /// Stop the engine
    Stop {
        /// Shut the running machines down too
        #[arg(long)]
        machines: bool,
    },
    /// Stop the engine (when no machine runs) and start it again
    Restart,
    /// Where the engine's log is
    Log,
}

struct Ctx {
    json: bool,
    color: bool,
}

type Res = Result<(), String>;

fn err(e: ClientError) -> String {
    e.to_string()
}

fn connect() -> Result<Client, String> {
    Client::connect().map_err(err)
}

pub fn main() -> i32 {
    let cli = Cli::parse();
    let ctx = Ctx { json: cli.json, color: std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none() };
    match run(cli.command, &ctx) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("vcube: {e}");
            1
        }
    }
}

fn print_json(v: &impl serde::Serialize) {
    println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
}

fn paint(ctx: &Ctx, code: &str, text: &str) -> String {
    if ctx.color { format!("\x1b[{code}m{text}\x1b[0m") } else { text.to_owned() }
}

fn state_name(s: MachineState) -> &'static str {
    match s {
        MachineState::Stopped => "stopped",
        MachineState::Starting => "starting",
        MachineState::Running => "running",
        MachineState::Paused => "paused",
        MachineState::Stopping => "stopping",
    }
}

fn state_text(ctx: &Ctx, s: MachineState) -> String {
    let code = match s {
        MachineState::Running => "32",
        MachineState::Paused | MachineState::Starting | MachineState::Stopping => "33",
        MachineState::Stopped => "2",
    };
    paint(ctx, code, state_name(s))
}

fn os_name(os: GuestOs) -> &'static str {
    match os {
        GuestOs::Linux => "Linux",
        GuestOs::Windows => "Windows",
        GuestOs::Other => "Other",
    }
}

fn bytes(n: u64) -> String {
    let n = n as f64;
    if n >= (1u64 << 30) as f64 {
        format!("{:.1} GiB", n / (1u64 << 30) as f64)
    } else if n >= (1u64 << 20) as f64 {
        format!("{:.0} MiB", n / (1u64 << 20) as f64)
    } else if n >= 1024.0 {
        format!("{:.0} KiB", n / 1024.0)
    } else {
        format!("{n:.0} B")
    }
}

/// `8G`, `512M`, `1T`, or a number of `unit` (in MiB).
fn parse_size_mib(text: &str, unit_mib: u64) -> Result<u64, String> {
    let t = text.trim().to_ascii_uppercase();
    let t = t.trim_end_matches("IB").trim_end_matches('B');
    let (num, mult) = match t.chars().last() {
        Some('K') => (&t[..t.len() - 1], 0.0009765625),
        Some('M') => (&t[..t.len() - 1], 1.0),
        Some('G') => (&t[..t.len() - 1], 1024.0),
        Some('T') => (&t[..t.len() - 1], 1024.0 * 1024.0),
        _ => (t, unit_mib as f64),
    };
    let n: f64 = num.trim().parse().map_err(|_| format!("{text:?} is not a size (like 8G or 512M)"))?;
    if n < 0.0 {
        return Err(format!("{text:?} is negative"));
    }
    Ok((n * mult).round() as u64)
}

fn bus(b: Bus) -> DiskBus {
    match b {
        Bus::Virtio => DiskBus::Virtio,
        Bus::Nvme => DiskBus::Nvme,
        Bus::Sata => DiskBus::Sata,
    }
}

fn confirm(question: &str) -> bool {
    if !std::io::stdin().is_terminal() {
        return false;
    }
    print!("{question} [y/N] ");
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    let _ = std::io::stdin().read_line(&mut answer);
    matches!(answer.trim().to_lowercase().as_str(), "y" | "yes")
}

fn details(c: &mut Client, vm: &str) -> Result<MachineDetails, String> {
    c.call(method::VM_GET, json!({"id": vm})).map_err(err)
}

fn run(command: Command, ctx: &Ctx) -> Res {
    match command {
        Command::List => {
            let mut c = connect()?;
            let list: Vec<MachineSummary> = c.call(method::VM_LIST, json!({})).map_err(err)?;
            if ctx.json {
                print_json(&list);
                return Ok(());
            }
            if list.is_empty() {
                println!("No machines yet. Create one with: vcube create NAME --iso INSTALLER.iso");
                return Ok(());
            }
            let w = list.iter().map(|m| m.name.chars().count()).max().unwrap_or(4).max(4);
            println!("{}", paint(ctx, "1", &format!("{:<w$}  {:<9}  {:<8}  {:>4}  {:>9}  {:>6}  ID", "NAME", "STATE", "OS", "CPUS", "MEMORY", "CPU%")));
            for m in &list {
                if let Some(e) = &m.config_error {
                    println!("{:<w$}  {}  {}", m.name, paint(ctx, "31", "broken   "), e);
                    continue;
                }
                let cpu = if m.state.is_active() { format!("{:.0}", m.usage.cpu * 100.0) } else { "-".into() };
                let state = state_text(ctx, m.state);
                let pad = 9usize.saturating_sub(state_name(m.state).len());
                println!(
                    "{:<w$}  {}{}  {:<8}  {:>4}  {:>9}  {:>6}  {}",
                    m.name,
                    state,
                    " ".repeat(pad),
                    os_name(m.os),
                    m.vcpus,
                    bytes(m.memory_mib << 20),
                    cpu,
                    &m.id.to_string()[..8]
                );
            }
            Ok(())
        }
        Command::Show { vm } => {
            let mut c = connect()?;
            let d = details(&mut c, &vm)?;
            if ctx.json {
                print_json(&d);
                return Ok(());
            }
            show(ctx, &d);
            Ok(())
        }
        Command::Create(a) => {
            let mut c = connect()?;
            let disk_gib = if a.existing_disk.is_some() { 0 } else { parse_size_mib(&a.disk, 1024)?.div_ceil(1024) };
            let memory_mib = a.memory.as_deref().map(|m| parse_size_mib(m, 1)).transpose()?.unwrap_or(0);
            let p = CreateParams {
                name: a.name,
                os: match a.os {
                    Os::Linux => GuestOs::Linux,
                    Os::Windows => GuestOs::Windows,
                    Os::Other => GuestOs::Other,
                },
                vcpus: a.cpus.unwrap_or(0),
                memory_mib,
                disk_gib,
                disk_bus: a.disk_bus.map(bus),
                existing_disk: a.existing_disk,
                copy_disk: a.copy,
                iso: a.iso,
                secure_boot: a.no_secure_boot.then_some(false),
                start: a.start,
                config: None,
            };
            let d: MachineDetails = c.call(method::VM_CREATE, p).map_err(err)?;
            if ctx.json {
                print_json(&d);
            } else {
                println!(
                    "Created {} ({}): {} CPUs, {} memory{}.",
                    d.config.name,
                    d.config.id,
                    d.config.cpu.vcpus,
                    bytes(d.config.memory.size_mib << 20),
                    if d.summary.state.is_active() { ", running" } else { "" }
                );
            }
            Ok(())
        }
        Command::Start { vms, view } => {
            let mut c = connect()?;
            for vm in &vms {
                let s: MachineSummary = c.call(method::VM_START, json!({"id": vm})).map_err(err)?;
                if !ctx.json {
                    println!("{} is running.", s.name);
                    for n in &s.notices {
                        println!("  {} {n}", paint(ctx, "33", "note:"));
                    }
                }
                if view {
                    open_window(vm)?;
                }
            }
            Ok(())
        }
        Command::Stop { vms, force, wait, timeout } => {
            let mut c = connect()?;
            for vm in &vms {
                let p = StopParams { id: vm.clone(), mode: if force { StopMode::PowerOff } else { StopMode::Shutdown }, wait, timeout_s: timeout };
                let s: MachineSummary = c.call(method::VM_STOP, p).map_err(err)?;
                if !ctx.json {
                    println!(
                        "{} {}",
                        s.name,
                        if s.state == MachineState::Stopped {
                            "is off."
                        } else if force {
                            "is turning off."
                        } else {
                            "is shutting down."
                        }
                    );
                }
            }
            Ok(())
        }
        Command::Reboot { vm } => simple(method::VM_REBOOT, &vm, "is restarting."),
        Command::Reset { vm } => simple(method::VM_RESET, &vm, "was reset."),
        Command::Pause { vm } => simple(method::VM_PAUSE, &vm, "is paused."),
        Command::Resume { vm } => simple(method::VM_RESUME, &vm, "is running."),
        Command::Delete { vm, yes } => {
            let mut c = connect()?;
            let d = details(&mut c, &vm)?;
            if !yes && !confirm(&format!("Delete {} and everything in {}?", d.config.name, d.dir.display())) {
                return Err("not deleted (use --yes to skip the question)".into());
            }
            c.call::<Value>(method::VM_DELETE, json!({"id": d.config.id})).map_err(err)?;
            println!("Deleted {}.", d.config.name);
            Ok(())
        }
        Command::Clone { vm, name, linked } => {
            let mut c = connect()?;
            let d: MachineDetails = c.call(method::VM_CLONE, json!({"id": vm, "name": name, "linked": linked})).map_err(err)?;
            println!("Made {} ({}).", d.config.name, d.config.id);
            Ok(())
        }
        Command::Import { dir } => {
            let mut c = connect()?;
            let dir = std::path::absolute(&dir).map_err(|e| e.to_string())?;
            let d: MachineDetails = c.call(method::VM_IMPORT, json!({"path": dir})).map_err(err)?;
            println!("Imported {} ({}).", d.config.name, d.config.id);
            Ok(())
        }
        Command::Rename { vm, name } => {
            let mut c = connect()?;
            let mut d = details(&mut c, &vm)?;
            let old = d.config.name.clone();
            d.config.name = name;
            let r: UpdateResult = c.call(method::VM_UPDATE, json!({"id": d.config.id, "config": d.config})).map_err(err)?;
            println!("Renamed {old} to {}.", r.machine.config.name);
            Ok(())
        }
        Command::Edit { vm } => edit(&vm),
        Command::Config { vm, key, value } => config(ctx, &vm, key, value),
        Command::Disk(d) => disk(ctx, d),
        Command::Cd { vm, iso, drive } => {
            let mut c = connect()?;
            let iso = iso.map(|p| std::path::absolute(p).map_err(|e| e.to_string())).transpose()?;
            let ejecting = iso.is_none();
            c.call::<Value>(method::VM_MEDIA, json!({"id": vm, "index": drive, "path": iso})).map_err(err)?;
            println!("{}", if ejecting { "Ejected." } else { "Inserted." });
            Ok(())
        }
        Command::Usb(u) => usb(ctx, u),
        Command::Snapshot(s) => snapshot(ctx, s),
        Command::Keys { vm, combo } => {
            let mut c = connect()?;
            c.call::<Value>(method::VM_KEYS, json!({"id": vm, "combo": combo})).map_err(err)?;
            Ok(())
        }
        Command::Type { vm, text } => {
            let mut c = connect()?;
            let n: usize = c.call(method::VM_TYPE, json!({"id": vm, "text": text})).map_err(err)?;
            if n < text.chars().count() {
                eprintln!("vcube: {} characters have no key on a US keyboard and were left out", text.chars().count() - n);
            }
            Ok(())
        }
        Command::Screenshot { vm, output } => {
            let mut c = connect()?;
            let d = details(&mut c, &vm)?;
            let r: Value = c.call(method::VM_SCREENSHOT, json!({"id": d.config.id})).map_err(err)?;
            let png = base64::engine::general_purpose::STANDARD.decode(r["png"].as_str().unwrap_or_default()).map_err(|e| e.to_string())?;
            let path = output.unwrap_or_else(|| PathBuf::from(format!("{}-screenshot.png", d.config.name.replace(['/', ' '], "-"))));
            std::fs::write(&path, png).map_err(|e| format!("{}: {e}", path.display()))?;
            println!("Saved {} ({}×{}).", path.display(), r["width"], r["height"]);
            Ok(())
        }
        Command::Log { vm, lines } => {
            let mut c = connect()?;
            let text: String = c.call(method::VM_LOG, json!({"id": vm, "lines": lines})).map_err(err)?;
            println!("{text}");
            Ok(())
        }
        Command::Cmdline { vm } => {
            let mut c = connect()?;
            let r: Value = c.call(method::VM_COMMAND_LINE, json!({"id": vm})).map_err(err)?;
            if ctx.json {
                print_json(&r);
                return Ok(());
            }
            let args: Vec<String> = serde_json::from_value(r["args"].clone()).unwrap_or_default();
            let quoted: Vec<String> = args.iter().map(|a| shell_quote(a)).collect();
            println!("{}", quoted.join(" \\\n    "));
            for n in r["notices"].as_array().into_iter().flatten() {
                eprintln!("note: {}", n.as_str().unwrap_or_default());
            }
            Ok(())
        }
        Command::View { vm } => open_window(&vm),
        Command::Headset { vm, state } => {
            let mut c = connect()?;
            c.call::<Value>(method::VM_HEADSET, json!({"id": vm, "show": matches!(state, OnOff::On)})).map_err(err)?;
            Ok(())
        }
        Command::Watch => {
            let mut c = connect()?;
            c.subscribe().map_err(err)?;
            loop {
                let e = c.next_event().map_err(err)?;
                if ctx.json {
                    println!("{}", serde_json::to_string(&e).unwrap_or_default());
                    continue;
                }
                match e {
                    Event::MachineAdded { machine } => println!("added    {}", machine.name),
                    Event::MachineRemoved { id } => println!("removed  {id}"),
                    Event::MachineChanged { machine } => println!("{:<8} {}", state_name(machine.state), machine.name),
                    Event::Notice { text, .. } => println!("notice   {text}"),
                    Event::Clipboard { id, text } => println!("clipboard {id}: {} characters", text.chars().count()),
                    Event::Progress { text, done, .. } => println!("{}  {text}", if done { "done    " } else { "working " }),
                    Event::HostChanged => println!("host     changed"),
                    Event::Stats { .. } => {}
                }
            }
        }
        Command::Host { command } => host(ctx, command.unwrap_or(HostCommand::Info { refresh: false })),
        Command::Engine(e) => engine(ctx, e),
        Command::Completions { shell } => {
            clap_complete::generate(shell, &mut Cli::command(), "vcube", &mut std::io::stdout());
            Ok(())
        }
    }
}

fn simple(m: &str, vm: &str, done: &str) -> Res {
    let mut c = connect()?;
    let d = details(&mut c, vm)?;
    c.call::<Value>(m, json!({"id": d.config.id})).map_err(err)?;
    println!("{} {done}", d.config.name);
    Ok(())
}

fn shell_quote(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_=./:,+@%".contains(c)) {
        s.to_owned()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

fn open_window(vm: &str) -> Res {
    let exe = std::env::current_exe().ok();
    let near = exe.as_deref().and_then(|e| e.parent()).map(|d| d.join("virtualcube")).filter(|p| p.is_file());
    let program = near.unwrap_or_else(|| PathBuf::from("virtualcube"));
    std::process::Command::new(&program)
        .args(["--machine", vm])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot open the window ({}): {e}", program.display()))?;
    Ok(())
}

fn show(ctx: &Ctx, d: &MachineDetails) {
    let c = &d.config;
    let s = &d.summary;
    let h = |t: &str| paint(ctx, "1", t);
    println!("{}  {}", h(&c.name), state_text(ctx, s.state));
    if !c.description.is_empty() {
        println!("{}", c.description);
    }
    println!("  ID         {}", c.id);
    println!("  Directory  {}", d.dir.display());
    println!("  System     {}", os_name(c.os));
    println!("  CPUs       {} ({})", c.cpu.vcpus, c.cpu.model);
    println!("  Memory     {}", bytes(c.memory.size_mib << 20));
    println!("  Graphics   {:?}{}", c.gpu.mode, if c.gpu.venus { " + Vulkan" } else { "" });
    println!("  Firmware   {:?}{}{}", c.firmware.kind, if c.firmware.secure_boot { ", Secure Boot" } else { "" }, if c.firmware.tpm { ", TPM" } else { "" });
    for disk in &d.disks {
        println!(
            "  Disk {}     {} ({:?}, {}, {} of {} used){}",
            disk.index,
            disk.path.display(),
            c.disks[disk.index].bus,
            disk.format,
            bytes(disk.actual_size),
            bytes(disk.virtual_size),
            if disk.exists { "" } else { " — missing" }
        );
    }
    for (i, cd) in c.cdroms.iter().enumerate() {
        println!("  CD {i}       {}", cd.display());
    }
    for (i, n) in c.network.iter().enumerate() {
        println!("  Network {i}  {:?} ({:?}, {})", n.mode, n.model, n.mac);
    }
    if let Some(r) = &d.runtime {
        println!("  QEMU       {} {} (pid {}, {})", r.qemu.display(), r.qemu_version, r.pid, r.accelerator);
        println!("  Usage      {:.0}% CPU, {} memory", s.usage.cpu * 100.0, bytes(s.usage.memory));
        if !r.usb.is_empty() {
            println!("  USB        {}", r.usb.join(", "));
        }
    }
    let g = &s.guest;
    if g.connected {
        println!("  Guest      {} ({}), {}", g.os_name, g.kernel, g.hostname);
        if !g.addresses.is_empty() {
            println!("  Addresses  {}", g.addresses.join(", "));
        }
        if !g.gpu_renderer.is_empty() {
            println!("  Guest GPU  {} ({})", g.gpu_renderer, g.gpu_apis.join(", "));
        }
    } else if s.state.is_active() {
        println!("  Guest      no guest agent (install the guest tools from the CD in the machine)");
    }
    for n in &s.notices {
        println!("  {} {n}", paint(ctx, "33", "note:"));
    }
    if let Some(e) = &s.last_error {
        println!("  {} {e}", paint(ctx, "31", "error:"));
    }
}

fn edit(vm: &str) -> Res {
    let mut c = connect()?;
    let d = details(&mut c, vm)?;
    let dir = std::env::temp_dir().join(format!("vcube-edit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("vm.toml");
    let mut text = d.config.to_toml();
    let editor = std::env::var("VISUAL").or_else(|_| std::env::var("EDITOR")).unwrap_or_else(|_| "vi".into());
    loop {
        std::fs::write(&path, &text).map_err(|e| e.to_string())?;
        let status =
            std::process::Command::new("sh").arg("-c").arg(format!("{editor} \"$1\"")).arg("sh").arg(&path).status().map_err(|e| format!("{editor}: {e}"))?;
        if !status.success() {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(format!("{editor} failed; nothing changed"));
        }
        let edited = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        if edited == text {
            let _ = std::fs::remove_dir_all(&dir);
            println!("No change.");
            return Ok(());
        }
        let result = VmConfig::from_toml(&edited)
            .map_err(|e| e.to_string())
            .and_then(|cfg| c.call::<UpdateResult>(method::VM_UPDATE, json!({"id": d.config.id, "config": cfg})).map_err(err));
        match result {
            Ok(r) => {
                let _ = std::fs::remove_dir_all(&dir);
                println!("Saved.{}", if r.restart_required { " It takes effect at the next start." } else { "" });
                return Ok(());
            }
            Err(e) => {
                eprintln!("vcube: {e}");
                if !confirm("Edit again?") {
                    let _ = std::fs::remove_dir_all(&dir);
                    return Err("nothing changed".into());
                }
                text = edited;
            }
        }
    }
}

fn config(ctx: &Ctx, vm: &str, key: Option<String>, value: Option<String>) -> Res {
    let mut c = connect()?;
    let d = details(&mut c, vm)?;
    let mut v = serde_json::to_value(&d.config).map_err(|e| e.to_string())?;
    let Some(key) = key else {
        if ctx.json {
            print_json(&v);
        } else {
            print!("{}", d.config.to_toml());
        }
        return Ok(());
    };
    let path: Vec<&str> = key.split('.').collect();
    let Some(value) = value else {
        let mut at = &v;
        for p in &path {
            at = match at {
                Value::Object(m) => m.get(*p),
                Value::Array(a) => p.parse::<usize>().ok().and_then(|i| a.get(i)),
                _ => None,
            }
            .ok_or_else(|| format!("{} has no setting {key:?}", d.config.name))?;
        }
        match at {
            Value::String(s) => println!("{s}"),
            other => println!("{}", serde_json::to_string_pretty(other).unwrap_or_default()),
        }
        return Ok(());
    };
    let new: Value = serde_json::from_str(&value).unwrap_or(Value::String(value.clone()));
    let mut at = &mut v;
    for (i, p) in path.iter().enumerate() {
        let last = i + 1 == path.len();
        at = match at {
            Value::Object(m) => {
                if last && !m.contains_key(*p) {
                    m.insert((*p).to_owned(), Value::Null);
                }
                m.get_mut(*p)
            }
            Value::Array(a) => p.parse::<usize>().ok().and_then(move |i| a.get_mut(i)),
            _ => None,
        }
        .ok_or_else(|| format!("{} has no setting {key:?}", d.config.name))?;
    }
    *at = new;
    let config: VmConfig = serde_json::from_value(v).map_err(|e| format!("{key}: {e}"))?;
    let r: UpdateResult = c.call(method::VM_UPDATE, json!({"id": d.config.id, "config": config})).map_err(err)?;
    println!("Saved.{}", if r.restart_required { " It takes effect at the next start." } else { "" });
    Ok(())
}

fn disk(ctx: &Ctx, cmd: DiskCommand) -> Res {
    let mut c = connect()?;
    match cmd {
        DiskCommand::List { vm } => {
            let d = details(&mut c, &vm)?;
            if ctx.json {
                print_json(&d.disks);
                return Ok(());
            }
            for disk in &d.disks {
                let cfg = &d.config.disks[disk.index];
                println!(
                    "{}  {:<7} {:<6} {:>10} ({} used)  {}",
                    disk.index,
                    format!("{:?}", cfg.bus),
                    disk.format,
                    bytes(disk.virtual_size),
                    bytes(disk.actual_size),
                    disk.path.display()
                );
            }
            Ok(())
        }
        DiskCommand::Add { vm, size, existing, bus: b, raw } => {
            let size_gib = size.as_deref().map(|s| parse_size_mib(s, 1024).map(|m| m.div_ceil(1024))).transpose()?.unwrap_or(0);
            let existing = existing.map(|p| std::path::absolute(p).map_err(|e| e.to_string())).transpose()?;
            let p = DiskAddParams { id: vm, size_gib, existing, bus: b.map(bus), format: Some(if raw { DiskFormat::Raw } else { DiskFormat::Qcow2 }) };
            let d: MachineDetails = c.call(method::VM_DISK_ADD, p).map_err(err)?;
            println!("Added disk {}.", d.disks.len() - 1);
            Ok(())
        }
        DiskCommand::Resize { vm, index, size } => {
            let size_gib = parse_size_mib(&size, 1024)?.div_ceil(1024);
            c.call::<Value>(method::VM_DISK_RESIZE, json!({"id": vm, "index": index, "size_gib": size_gib})).map_err(err)?;
            println!("Disk {index} is now {size_gib} GiB. Grow its partition in the guest to use the space.");
            Ok(())
        }
        DiskCommand::Remove { vm, index, delete } => {
            c.call::<Value>(method::VM_DISK_REMOVE, json!({"id": vm, "index": index, "delete_file": delete})).map_err(err)?;
            println!("Removed disk {index}.");
            Ok(())
        }
    }
}

fn usb(ctx: &Ctx, cmd: UsbCommand) -> Res {
    let mut c = connect()?;
    match cmd {
        UsbCommand::List => {
            let d: HostDevices = c.call(method::HOST_DEVICES, json!({})).map_err(err)?;
            if ctx.json {
                print_json(&d.usb);
                return Ok(());
            }
            for u in &d.usb {
                println!("{}  {:<8} {}{}", u.id, u.port, u.name, if u.vr { "  (VR)" } else { "" });
            }
            Ok(())
        }
        UsbCommand::Attach { vm, device } => {
            c.call::<Value>(method::VM_USB_ATTACH, json!({"id": vm, "device": device})).map_err(err)?;
            println!("Plugged in {device}.");
            Ok(())
        }
        UsbCommand::Detach { vm, device } => {
            c.call::<Value>(method::VM_USB_DETACH, json!({"id": vm, "device": device})).map_err(err)?;
            println!("Unplugged {device}.");
            Ok(())
        }
    }
}

fn snapshot(ctx: &Ctx, cmd: SnapshotCommand) -> Res {
    let mut c = connect()?;
    match cmd {
        SnapshotCommand::List { vm } => {
            let list: Vec<Snapshot> = c.call(method::VM_SNAPSHOT_LIST, json!({"id": vm})).map_err(err)?;
            if ctx.json {
                print_json(&list);
            } else if list.is_empty() {
                println!("No snapshots.");
            } else {
                for s in &list {
                    println!("{}  {}", format_time(s.created), s.name);
                }
            }
            Ok(())
        }
        SnapshotCommand::Create { vm, name } => {
            c.call::<Value>(method::VM_SNAPSHOT_CREATE, json!({"id": vm, "name": name})).map_err(err)?;
            println!("Took snapshot {name:?}.");
            Ok(())
        }
        SnapshotCommand::Revert { vm, name, yes } => {
            if !yes && !confirm(&format!("Go back to {name:?}? What changed since is lost.")) {
                return Err("nothing changed (use --yes to skip the question)".into());
            }
            c.call::<Value>(method::VM_SNAPSHOT_REVERT, json!({"id": vm, "name": name})).map_err(err)?;
            println!("Back at {name:?}.");
            Ok(())
        }
        SnapshotCommand::Delete { vm, name } => {
            c.call::<Value>(method::VM_SNAPSHOT_DELETE, json!({"id": vm, "name": name})).map_err(err)?;
            println!("Deleted snapshot {name:?}.");
            Ok(())
        }
    }
}

fn format_time(secs: u64) -> String {
    // SAFETY: localtime_r fills `tm`.
    unsafe {
        let t = secs as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        format!("{:04}-{:02}-{:02} {:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min)
    }
}

fn host(ctx: &Ctx, cmd: HostCommand) -> Res {
    let mut c = connect()?;
    match cmd {
        HostCommand::Info { refresh } => {
            let r: HostReport = c.call(method::HOST_INFO, json!({"refresh": refresh})).map_err(err)?;
            if ctx.json {
                print_json(&r);
                return Ok(());
            }
            println!("{}", paint(ctx, "1", &format!("{} — {} ({} CPUs, {})", r.distro, r.cpu_model, r.cpus, bytes(r.memory_mib << 20))));
            println!("Linux {}, {}", r.kernel, r.arch);
            for q in &r.qemu {
                println!("QEMU {} at {}{}", q.version, q.path.display(), if q.preferred { " (preferred)" } else { "" });
                println!("     {}", q.features.join(" "));
            }
            println!();
            let mut fixes = Vec::new();
            for cap in &r.capabilities {
                let mark = if cap.available { paint(ctx, "32", "✓") } else { paint(ctx, "31", "✗") };
                println!("{mark} {:<12} {}", cap.id, cap.detail);
                if let Some(f) = &cap.fix {
                    println!("  {:<12} fix: {}", "", f.command);
                    if !fixes.contains(&f.id) {
                        fixes.push(f.id.clone());
                    }
                }
            }
            if !fixes.is_empty() {
                println!("\nInstall what is missing with: vcube host fix {}", fixes.join(" "));
            }
            Ok(())
        }
        HostCommand::Fix { mut ids, all } => {
            if all || ids.is_empty() {
                let r: HostReport = c.call(method::HOST_INFO, json!({"refresh": true})).map_err(err)?;
                ids = r.capabilities.iter().filter_map(|c| c.fix.as_ref()).filter(|f| f.automatic).map(|f| f.id.clone()).collect();
                ids.dedup();
                if ids.is_empty() {
                    println!("Nothing to fix.");
                    return Ok(());
                }
                if !all {
                    println!("Fixes: {}. Run `vcube host fix --all` to install them all.", ids.join(", "));
                    return Ok(());
                }
            }
            println!("Installing {} (you may be asked for your password)…", ids.join(", "));
            c.set_timeout(None).map_err(|e| e.to_string())?;
            let r: FixResult = c.call(method::HOST_FIX, json!({"ids": ids})).map_err(err)?;
            println!("Done.{}", if r.relogin { " Log out and in again for the new groups to apply." } else { "" });
            Ok(())
        }
        HostCommand::Devices => {
            let d: HostDevices = c.call(method::HOST_DEVICES, json!({})).map_err(err)?;
            if ctx.json {
                print_json(&d);
                return Ok(());
            }
            println!("{}", paint(ctx, "1", "PCI"));
            for p in &d.pci {
                let mut tags = Vec::new();
                if p.is_gpu {
                    tags.push("GPU".to_owned());
                }
                if p.vfio {
                    tags.push("vfio".to_owned());
                }
                if p.in_use {
                    tags.push("in use by the host".to_owned());
                }
                if let Some(g) = p.iommu_group {
                    tags.push(format!("group {g}"));
                }
                println!("  {}  {}  [{}]", p.address, p.name, tags.join(", "));
            }
            println!("{}", paint(ctx, "1", "USB"));
            for u in &d.usb {
                println!("  {}  {}", u.id, u.name);
            }
            println!("{}", paint(ctx, "1", "GPU render nodes"));
            for n in &d.render_nodes {
                println!("  {}  {}{}", n.path.display(), n.name, if n.usable { "" } else { " (no access)" });
            }
            if !d.cameras.is_empty() {
                println!("{}", paint(ctx, "1", "Cameras"));
                for cam in &d.cameras {
                    println!("  {}  {}", cam.path.display(), cam.name);
                }
            }
            if !d.bridges.is_empty() {
                println!("{} {}", paint(ctx, "1", "Bridges:"), d.bridges.join(", "));
            }
            Ok(())
        }
    }
}

fn engine(ctx: &Ctx, cmd: EngineCommand) -> Res {
    match cmd {
        EngineCommand::Status => match Client::connect_with(&vcube_api::paths::socket_path(), false) {
            Ok(c) => {
                let i = c.engine().cloned().ok_or("no answer")?;
                if ctx.json {
                    print_json(&i);
                } else {
                    println!("The engine {} runs (pid {}), with {} machine(s) running.", i.version, i.pid, i.running);
                    println!("Socket: {}\nMachines: {}", i.socket.display(), i.machines_dir.display());
                }
                Ok(())
            }
            Err(_) => {
                println!("The engine does not run.");
                Ok(())
            }
        },
        EngineCommand::Stop { machines } => {
            let Ok(mut c) = Client::connect_with(&vcube_api::paths::socket_path(), false) else {
                println!("The engine does not run.");
                return Ok(());
            };
            c.call::<Value>(method::SHUTDOWN, json!({"stop_machines": machines})).map_err(err)?;
            println!("The engine is stopping.");
            Ok(())
        }
        EngineCommand::Restart => {
            if let Ok(mut c) = Client::connect_with(&vcube_api::paths::socket_path(), false) {
                c.call::<Value>(method::SHUTDOWN, json!({})).map_err(err)?;
                drop(c);
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
                while std::os::unix::net::UnixStream::connect(vcube_api::paths::socket_path()).is_ok() && std::time::Instant::now() < deadline {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
            }
            let c = connect()?;
            println!("The engine {} runs.", c.engine().map(|i| i.version.as_str()).unwrap_or("?"));
            Ok(())
        }
        EngineCommand::Log => {
            match vcube_api::paths::state_dir() {
                Some(d) => println!("{}", d.join("engine.log").display()),
                None => return Err("no state directory".into()),
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(parse_size_mib("8G", 1).unwrap(), 8192);
        assert_eq!(parse_size_mib("512M", 1).unwrap(), 512);
        assert_eq!(parse_size_mib("4096", 1).unwrap(), 4096);
        assert_eq!(parse_size_mib("64", 1024).unwrap(), 65536);
        assert_eq!(parse_size_mib("1.5GiB", 1).unwrap(), 1536);
        assert!(parse_size_mib("lots", 1).is_err());
        assert_eq!(shell_quote("a b"), "'a b'");
        assert_eq!(shell_quote("-device"), "-device");
        Cli::command().debug_assert();
    }
}
