use logisim_spice::{ExtractedNetlist, SolverBackend, SpiceMeasurement, SpiceSimulationReport};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::Path,
    process::{Child, Command, Stdio},
};

#[derive(Serialize, Deserialize)]
struct Metadata {
    backend: String,
    normalized_deck: String,
    step_labels: Vec<String>,
    measurements: Vec<SpiceMeasurement>,
    warnings: Vec<String>,
    console_log: Vec<String>,
}

// Run the solver in a child so cancelling a native solver never interrupts the editor.
pub fn run_spice_worker(dir: &Path) -> anyhow::Result<()> {
    let backend = fs::read_to_string(dir.join("backend"))?;
    let deck = fs::read_to_string(dir.join("input.cir"))?;
    let report = logisim_spice::simulate_netlist(
        &deck,
        Some(&std::env::current_dir()?),
        SolverBackend::parse(&backend),
    )?;
    use std::io::Write;
    fs::File::create_new(dir.join("output.raw"))?.write_all(&logisim_spice::write_raw_binary(
        &report.result,
        "Simulation",
    )?)?;
    let meta = Metadata {
        backend: report.backend_used.into(),
        normalized_deck: report.normalized_deck,
        step_labels: report.step_labels,
        measurements: report.measurements,
        warnings: report.warnings,
        console_log: report.console_log,
    };
    serde_json::to_writer(fs::File::create_new(dir.join("report.json"))?, &meta)?;
    Ok(())
}

pub(crate) struct Job {
    child: Child,
    temp: tempfile::TempDir,
    extracted: Option<ExtractedNetlist>,
    top: String,
    revision: u64,
}

impl Drop for Job {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl crate::IdeController {
    pub(crate) fn start_spice(&mut self, path: Option<&Path>) -> anyhow::Result<()> {
        anyhow::ensure!(self.spice.job.is_none(), "A simulation is running");
        let top = self.project.current_circuit.clone();
        let backend = SolverBackend::parse(&self.spice.backend);
        let temp = tempfile::tempdir()?;
        let dir = temp.path().canonicalize()?;
        let extracted = if let Some(path) = path {
            fs::write(
                dir.join("input.cir"),
                logisim_spice::decode_ltspice_bytes(&fs::read(path)?),
            )?;
            None
        } else {
            let cmd = self.spice.analysis_cmd.trim();
            let mut opts = logisim_spice::SpiceRunOptions {
                backend,
                digital_vdd: 5.,
                analysis_override: None,
            };
            if !cmd.is_empty() && !cmd.eq_ignore_ascii_case("auto") {
                opts.analysis_override = Some(format!(".{}", cmd.trim_start_matches('.')));
            }
            let netlist = logisim_spice::extract_spice_netlist(
                &self.project.file.circuits[&top],
                Some(&self.project.root_state),
                &opts,
            )?;
            fs::write(dir.join("input.cir"), &netlist.deck)?;
            Some(netlist)
        };
        fs::write(dir.join("backend"), backend.as_str())?;
        let mut cmd = Command::new(std::env::current_exe()?);
        if let Some(base) = path
            .or(self.project.file.file_path.as_deref())
            .and_then(Path::parent)
            .filter(|p| !p.as_os_str().is_empty())
        {
            cmd.current_dir(base);
        }
        let log = fs::File::create_new(dir.join("log"))?;
        let child = cmd
            .arg("--spice-worker")
            .arg(&dir)
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .spawn()?;
        self.spice.job = Some(Job {
            child,
            temp,
            extracted,
            top,
            revision: self.project.revision,
        });
        self.spice.status = "Running simulation…".into();
        Ok(())
    }

    pub(crate) fn poll_spice(&mut self) -> anyhow::Result<bool> {
        let Some(job) = self.spice.job.as_mut() else {
            return Ok(true);
        };
        let Some(status) = job.child.try_wait()? else {
            return Ok(false);
        };
        let job = self.spice.job.take().unwrap();
        let dir = job.temp.path();
        if !status.success() {
            let log = fs::read_to_string(dir.join("log"))?;
            anyhow::bail!(
                "Solver {status}: {}",
                log.lines().last().unwrap_or("No diagnostic")
            );
        }
        let meta: Metadata = serde_json::from_reader(fs::File::open(dir.join("report.json"))?)?;
        let report = SpiceSimulationReport {
            backend_used: SolverBackend::parse(&meta.backend).as_str(),
            result: logisim_spice::read_raw_file(dir.join("output.raw"))?,
            normalized_deck: meta.normalized_deck,
            measurements: meta.measurements,
            step_labels: meta.step_labels,
            warnings: meta.warnings,
            console_log: meta.console_log,
        };
        if let Some(netlist) = job.extracted.as_ref() {
            anyhow::ensure!(
                self.project.revision == job.revision && self.project.current_circuit == job.top,
                "Design changed during simulation. Rerun the analysis."
            );
            logisim_spice::apply_spice_solution_to_project(&mut self.project, netlist, &report);
        }
        self.spice.netlist_text = fs::read_to_string(dir.join("input.cir"))?;
        self.store_spice_report(report);
        Ok(true)
    }
}
