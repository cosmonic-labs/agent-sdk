//! The host the runner plays: the bindings, the per-store state, and the
//! shared `Host` every store of a test points at (the scripted model, the
//! tools, the session and the record).
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use wasmtime::Engine;
use wasmtime::component::{Component, HasSelf, Linker, ResourceTable};
use wasmtime_wasi::cli::{IsTerminal, StdoutStream};
use wasmtime_wasi::{FsPerms, WasiCtx, WasiCtxBuilder, WasiCtxView, WasiView};
use wasmtime_wasi_http::{WasiHttpCtx, WasiHttpCtxView, WasiHttpView};

use crate::gate::Gate;
use crate::record::{Record, Refusal, Refused};
use crate::spec;

pub mod bindings {
    wasmtime::component::bindgen!({
        path: "wit-host",
        world: "agent-under-test",
        imports: { default: trappable },
        exports: { default: async },
        with: {
            "cosmonic:agent/inference-types@0.4.2.model": super::ModelHandle,
            "wasi:clocks": wasmtime_wasi::p3::bindings::clocks,
        },
        require_store_data_send: true,
    });
}

pub mod tool_bindings {
    wasmtime::component::bindgen!({
        path: "wit-host",
        world: "tool-under-test",
        exports: { default: async },
        with: {
            "cosmonic:agent/inference-types": super::bindings::cosmonic::agent::inference_types,
            "cosmonic:agent/tool-types": super::bindings::cosmonic::agent::tool_types,
        },
        require_store_data_send: true,
    });
}

pub use bindings::cosmonic::agent::{
    chat, inference_types as types, models, run_types, session, tool_types, tools,
};

pub struct ModelHandle;

/// A tool the host knows: offered to the agent if granted.
pub struct Offered {
    pub def: tool_types::ToolDef,
    pub source: Source,
}

pub enum Source {
    Stub(Vec<Result<tool_types::ToolResponse, tool_types::CallError>>),
    Component(Arc<ToolComponent>),
}

pub struct ToolComponent {
    pub name: String,
    pub component: Component,
    pub hosts: Vec<String>,
    pub folders: Vec<spec::Folder>,
}

/// One scripted reply, with the ids its tool calls get.
pub struct Scripted {
    pub reply: spec::Reply,
    pub ids: Vec<String>,
}

pub use crate::session_store::Session;

/// Everything a test's stores share.
pub struct Host {
    pub engine: Engine,
    pub linker: Linker<State>,
    /// Tool components get WASI and the shared types, never the model, the
    /// session or other tools.
    pub tool_linker: Linker<State>,
    pub alias: String,
    /// The test's time limit in seconds, for every store.
    pub timeout: u64,
    pub replies: Mutex<VecDeque<Scripted>>,
    pub script_len: usize,
    /// Every tool the test declares, set once tool components are listed.
    pub tools: OnceLock<Vec<Offered>>,
    /// Granted tool names; `None` grants every declared tool.
    pub granted: Option<Vec<String>>,
    /// Changes to `granted` by the number of model calls served.
    pub tool_changes: Vec<spec::ToolChange>,
    pub stub_calls: Mutex<HashMap<String, usize>>,
    pub http: Vec<spec::HttpStub>,
    pub rec: Mutex<Record>,
    pub session: Mutex<Session>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Host {
    pub fn record(&self) -> MutexGuard<'_, Record> {
        lock(&self.rec)
    }

    pub fn session(&self) -> MutexGuard<'_, Session> {
        lock(&self.session)
    }

    pub fn replies(&self) -> MutexGuard<'_, VecDeque<Scripted>> {
        lock(&self.replies)
    }

    pub fn stub_calls(&self) -> MutexGuard<'_, HashMap<String, usize>> {
        lock(&self.stub_calls)
    }

    pub fn tools(&self) -> &[Offered] {
        self.tools.get().map(Vec::as_slice).unwrap_or_default()
    }

    /// The tool change in effect now, if one is.
    pub fn tool_change(&self) -> Option<&spec::ToolChange> {
        let served = self.record().model_calls.len();
        self.tool_changes
            .iter()
            .filter(|c| c.after_model_calls <= served)
            .max_by_key(|c| c.after_model_calls)
    }

    pub fn is_granted(&self, name: &str) -> bool {
        match self.tool_change() {
            Some(change) => change.tools.iter().any(|n| n == name),
            None => self
                .granted
                .as_ref()
                .is_none_or(|g| g.iter().any(|n| n == name)),
        }
    }

    /// The state for a store of component `by`, with its own grants.
    pub fn state(
        self: &Arc<Self>,
        by: &str,
        hosts: &[String],
        folders: &[spec::Folder],
    ) -> anyhow::Result<State> {
        let mut wasi = WasiCtxBuilder::new();
        stdio(&mut wasi);
        for f in folders {
            let perms = if f.writable {
                FsPerms::ReadWrite
            } else {
                FsPerms::ReadOnly
            };
            wasi.preopened_dir(&f.path, &f.guest, perms)
                .map_err(|e| anyhow::anyhow!("opening folder {}: {e}", f.path.display()))?;
        }
        // Sockets are never granted. Turning them on with a check that always
        // refuses is what lets the runner record an attempt.
        let host = Arc::clone(self);
        let who = by.to_string();
        wasi.allow_tcp(true)
            .allow_udp(true)
            .socket_addr_check(move |addr, _use| {
                host.record().refused.push(Refused {
                    by: who.clone(),
                    what: Refusal::Socket {
                        addr: addr.to_string(),
                    },
                });
                Box::pin(async { false })
            });
        Ok(State {
            table: ResourceTable::new(),
            wasi: wasi.build(),
            http: WasiHttpCtx::new(),
            gate: Gate {
                by: by.into(),
                hosts: hosts.to_vec(),
                host: Arc::clone(self),
            },
            host: Arc::clone(self),
        })
    }
}

/// Standard input and the terminal queries carry nothing (CONFORMANCE 2.11):
/// stdin is empty, and no stream is a terminal, even when the runner's own
/// stderr is one. A guest's stderr still reaches the runner's, for debugging.
fn stdio(wasi: &mut WasiCtxBuilder) {
    wasi.stdin(tokio::io::empty())
        .stderr(NotATerminal(std::io::stderr()));
}

/// An output stream that never reports a terminal.
struct NotATerminal<T>(T);

impl<T> IsTerminal for NotATerminal<T> {
    fn is_terminal(&self) -> bool {
        false
    }
}

impl<T: StdoutStream> StdoutStream for NotATerminal<T> {
    fn async_stream(&self) -> Box<dyn tokio::io::AsyncWrite + Send + Sync> {
        self.0.async_stream()
    }

    fn p2_stream(&self) -> Box<dyn wasmtime_wasi::p2::OutputStream> {
        self.0.p2_stream()
    }
}

pub struct State {
    pub table: ResourceTable,
    pub wasi: WasiCtx,
    pub http: WasiHttpCtx,
    pub gate: Gate,
    pub host: Arc<Host>,
}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

impl WasiHttpView for State {
    fn http(&mut self) -> WasiHttpCtxView<'_> {
        WasiHttpCtxView {
            ctx: &mut self.http,
            table: &mut self.table,
            hooks: &mut self.gate,
        }
    }
}

/// WASI (filesystem and sockets behind the grants), HTTP behind the gate,
/// and the `cosmonic:agent` types: what a tool component is linked with.
fn base(engine: &Engine) -> wasmtime::Result<Linker<State>> {
    let mut linker = Linker::new(engine);
    wasmtime_wasi::p2::add_to_linker_async(&mut linker)?;
    wasmtime_wasi::p3::add_to_linker(&mut linker)?;
    wasmtime_wasi_http::p2::add_only_http_to_linker_async(&mut linker)?;
    wasmtime_wasi_http::p3::add_to_linker(&mut linker)?;
    types::add_to_linker::<_, HasSelf<_>>(&mut linker, |s| s)?;
    tool_types::add_to_linker::<_, HasSelf<_>>(&mut linker, |s| s)?;
    Ok(linker)
}

pub fn tool_linker(engine: &Engine) -> wasmtime::Result<Linker<State>> {
    base(engine)
}

/// The agent's linker: the base plus the model, the session and its tools.
pub fn linker(engine: &Engine) -> wasmtime::Result<Linker<State>> {
    let mut linker = base(engine)?;
    models::add_to_linker::<_, HasSelf<_>>(&mut linker, |s| s)?;
    chat::add_to_linker::<_, HasSelf<_>>(&mut linker, |s| s)?;
    session::add_to_linker::<_, HasSelf<_>>(&mut linker, |s| s)?;
    crate::session_store::session::add_to_linker::<_, HasSelf<_>>(&mut linker, |s| s)?;
    tools::add_to_linker::<_, HasSelf<_>>(&mut linker, |s| s)?;
    run_types::add_to_linker::<_, HasSelf<_>>(&mut linker, |s| s)?;
    Ok(linker)
}

#[cfg(test)]
mod stdio_carries_nothing {
    use super::*;
    use wasmtime_wasi::cli::WasiCliView;
    use wasmtime_wasi::p2::StreamError;
    use wasmtime_wasi::p2::bindings::sync::cli as p2;
    use wasmtime_wasi::p2::bindings::sync::io::streams::HostInputStream;
    use wasmtime_wasi::p3::bindings::cli as p3;

    struct View {
        ctx: WasiCtx,
        table: ResourceTable,
    }

    impl WasiView for View {
        fn ctx(&mut self) -> WasiCtxView<'_> {
            WasiCtxView {
                ctx: &mut self.ctx,
                table: &mut self.table,
            }
        }
    }

    /// The runner's WASI context, as every component it runs gets it.
    fn view() -> View {
        let mut wasi = WasiCtxBuilder::new();
        stdio(&mut wasi);
        View {
            ctx: wasi.build(),
            table: ResourceTable::new(),
        }
    }

    /// Through the WASI 0.2 binding. WASI 0.3's `read-via-stream` reads the
    /// same configured stream, but reading it needs a running component.
    #[test]
    fn stdin_is_at_end_of_file() -> anyhow::Result<()> {
        let mut v = view();
        let stdin = p2::stdin::Host::get_stdin(&mut v.cli())?;
        match HostInputStream::blocking_read(&mut v.table, stdin, 1) {
            Err(StreamError::Closed) => Ok(()),
            other => anyhow::bail!("stdin read gave {other:?}, not end of file"),
        }
    }

    #[test]
    fn no_stream_is_a_terminal() -> anyhow::Result<()> {
        let mut v = view();
        let mut cli = v.cli();
        assert!(p2::terminal_stdin::Host::get_terminal_stdin(&mut cli)?.is_none());
        assert!(p2::terminal_stdout::Host::get_terminal_stdout(&mut cli)?.is_none());
        assert!(p2::terminal_stderr::Host::get_terminal_stderr(&mut cli)?.is_none());
        assert!(p3::terminal_stdin::Host::get_terminal_stdin(&mut cli)?.is_none());
        assert!(p3::terminal_stdout::Host::get_terminal_stdout(&mut cli)?.is_none());
        assert!(p3::terminal_stderr::Host::get_terminal_stderr(&mut cli)?.is_none());
        Ok(())
    }

    /// Holds even when the stream behind it is a terminal, as an inherited
    /// stderr is when the tests run in one.
    #[test]
    fn a_terminal_behind_it_is_hidden() {
        struct Tty;
        impl IsTerminal for Tty {
            fn is_terminal(&self) -> bool {
                true
            }
        }
        assert!(!NotATerminal(Tty).is_terminal());
    }
}

#[cfg(test)]
mod session_grants {
    use super::*;

    #[test]
    fn only_the_agent_linker_resolves_session_imports() -> anyhow::Result<()> {
        let mut config = wasmtime::Config::new();
        config.wasm_component_model_async(true);
        let engine = Engine::new(&config)?;
        for (version, binary) in [
            (
                "0.4.2",
                include_bytes!("../../fixtures/session-import/component-0.4.2.wat").as_slice(),
            ),
            (
                "0.5.0",
                include_bytes!("../../fixtures/session-import/component.wat").as_slice(),
            ),
        ] {
            let name = format!("cosmonic:agent/session@{version}");
            let component = Component::new(&engine, binary)?;
            let _ = linker(&engine)?.instantiate_pre(&component)?;
            let error = tool_linker(&engine)?
                .instantiate_pre(&component)
                .err()
                .expect("tool got session");
            assert!(format!("{error:#}").contains(&name), "{error:#}");
        }
        Ok(())
    }
}
