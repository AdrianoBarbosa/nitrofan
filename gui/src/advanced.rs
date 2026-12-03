//! Configurações avançadas: o serviço e o driver.

use crate::{
    system::{self, Driver, Snapshot, Task},
    theme, widgets,
};
use eframe::egui::{self, RichText};
use std::{
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

/// Linhas de saída guardadas e mostradas.
const LOG_LINES: usize = 8;
const REFRESH: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct Job {
    pub running: bool,
    pub log: Vec<String>,
    pub error: Option<String>,
    /// Terminou desde a última leitura do estado.
    finished: bool,
}

#[derive(Default)]
pub struct Advanced {
    pub snapshot: Snapshot,
    /// Quando o estado foi lido; os testes usam um estado fixo.
    refreshed: Option<Instant>,
    pub frozen: bool,
    pub job: Arc<Mutex<Job>>,
    /// Pedido feito na tela, executado depois de desenhá-la.
    pub requested: Option<Task>,
    /// Operação que remove algo e espera o segundo clique.
    confirm: Option<Task>,
}

impl Advanced {
    fn refresh(&mut self) {
        let finished = std::mem::take(&mut self.job.lock().unwrap().finished);
        if !self.frozen && (finished || self.refreshed.is_none_or(|at| at.elapsed() >= REFRESH)) {
            self.snapshot = system::snapshot();
            self.refreshed = Some(Instant::now());
        }
    }

    pub fn busy(&self) -> bool {
        self.job.lock().unwrap().running
    }

    /// Executa a operação pedida numa thread, para a janela não travar.
    pub fn start(&mut self, ctx: &egui::Context) {
        let Some(task) = self.requested.take() else {
            return;
        };
        {
            let mut job = self.job.lock().unwrap();
            if job.running {
                return;
            }
            *job = Job {
                running: true,
                ..Job::default()
            };
        }
        let (job, ctx) = (self.job.clone(), ctx.clone());
        thread::spawn(move || {
            let result = system::run(task, &mut |line| {
                let mut job = job.lock().unwrap();
                if job.log.len() == LOG_LINES {
                    job.log.remove(0);
                }
                job.log.push(line);
                ctx.request_repaint();
            });
            let mut job = job.lock().unwrap();
            job.running = false;
            job.finished = true;
            job.error = result.err();
            ctx.request_repaint();
        });
    }

    /// Botão que, para operações que removem algo, pede um segundo clique.
    fn button(&mut self, ui: &mut egui::Ui, enabled: bool, label: &str, task: Task, ask: bool) {
        let confirming = ask && self.confirm == Some(task);
        let text = if confirming {
            format!("Confirmar: {}", label.to_lowercase())
        } else {
            label.to_string()
        };
        if ui.add_enabled(enabled, egui::Button::new(text)).clicked() {
            if ask && !confirming {
                self.confirm = Some(task);
            } else {
                self.confirm = None;
                self.requested = Some(task);
            }
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, service_version: Option<&str>) {
        self.refresh();
        // O estado muda por fora (terminal, atualização); relê de tempos em tempos.
        ui.ctx().request_repaint_after(REFRESH);
        let now = self.snapshot.clone();
        let idle = !self.job.lock().unwrap().running;

        theme::title(ui, "Serviço");
        ui.label(match (now.installed, now.active) {
            (false, _) => "Não instalado.",
            (true, true) => "Instalado e rodando.",
            (true, false) => "Instalado, mas parado.",
        });
        if service_version.is_some_and(|v| v != env!("CARGO_PKG_VERSION")) {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "O serviço é de outra versão. Reinstale.",
            );
        }
        ui.horizontal_wrapped(|ui| {
            let label = if now.installed {
                "Reinstalar serviço"
            } else {
                "Instalar serviço"
            };
            self.button(ui, idle, label, Task::InstallService, false);
            self.button(
                ui,
                idle && now.installed,
                "Remover serviço",
                Task::RemoveService,
                true,
            );
        });
        ui.horizontal(|ui| {
            self.button(
                ui,
                idle && now.installed && !now.active,
                "Iniciar",
                Task::Start,
                false,
            );
            self.button(ui, idle && now.active, "Parar", Task::Stop, true);
        });
        if now.installed {
            ui.horizontal(|ui| {
                let mut on = now.enabled;
                let toggle = ui
                    .add_enabled_ui(idle, |ui| widgets::toggle(ui, &mut on))
                    .inner;
                if toggle.changed() {
                    self.requested = Some(Task::Boot(on));
                }
                ui.label("Iniciar com o computador");
            });
        }

        ui.add_space(8.0);
        theme::title(ui, "Driver");
        let current = now.loaded.map_or("original do kernel", Driver::name);
        ui.label(format!("{} · em uso: {current}", now.model));
        for driver in Driver::ALL {
            let installed = now.drivers[driver as usize];
            let in_use = now.loaded == Some(driver);
            let name = driver.name();
            let label = if in_use || installed {
                format!("Reinstalar {name}")
            } else {
                format!("Usar {name}")
            };
            // Trocar de driver remove o atual.
            let switching = now.loaded.is_some() && !in_use;
            ui.add_space(2.0);
            self.button(ui, idle, &label, Task::InstallDriver(driver), switching);
            ui.weak(match driver {
                Driver::Linuwu => "Padrão. Testado no AN515-57, com CoolBoost.",
                Driver::Sense => "Mais usado e com mais modelos. Sem CoolBoost.",
            });
        }
        ui.add_space(2.0);
        self.button(
            ui,
            idle && (now.drivers.contains(&true) || now.loaded.is_some()),
            "Remover drivers",
            Task::RemoveDrivers,
            true,
        );
        ui.weak("Compilar um driver leva alguns minutos e pede a senha de administrador.");

        let job = self.job.lock().unwrap();
        if job.running || !job.log.is_empty() || job.error.is_some() {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                theme::title(ui, "Última operação");
                if job.running {
                    ui.spinner();
                }
            });
            if job.running {
                ui.weak("A janela só fecha quando a operação terminar.");
            }
            for line in &job.log {
                ui.add(egui::Label::new(RichText::new(line).monospace().size(11.0)).wrap());
            }
            match &job.error {
                Some(error) => {
                    ui.colored_label(ui.visuals().error_fg_color, format!("Erro: {error}"));
                }
                None if !job.running => {
                    ui.label("Concluído.");
                }
                None => {}
            }
        }
    }
}
