mod analise;
mod ia;
mod jogo;
mod rede;

use std::{
    sync::mpsc::{self, Receiver},
    time::Duration,
};

use eframe::egui;
use tokio::sync::mpsc::UnboundedSender;

use analise::{Analise, NOMES_CASAS, Qualidade, Registro};
use ia::{RespostaIa, ServicoIa};
use jogo::{Jogo, Resultado, Simbolo};
use rede::{Comando, EventoRede, Mensagem};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Modo {
    Manual,
    AuxilioIa,
}

enum Estado {
    Menu,
    AguardandoOponente,
    Jogando {
        meu_simbolo: Simbolo,
    },
}

enum Dica {
    Nenhuma,
    Carregando {
        chave: u64,
    },
    Pronta {
        posicao: Option<usize>,
        motivo: String,
        verificacao: Option<Analise>,
        latencia: Duration,
    },
    Falhou {
        erro: String,
        plano_b: Option<usize>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EstadoRobo {
    Ocioso,
    Pensando,
    Avaliado(Qualidade),
    Indisponivel,
}

struct App {
    estado: Estado,
    modo: Modo,
    analisar: bool,
    jogo: Jogo,
    aviso: Option<String>,
    status_rede: String,
    comandos: Option<UnboundedSender<Comando>>,
    eventos: Option<Receiver<EventoRede>>,
    ia: ServicoIa,
    respostas_ia: Receiver<RespostaIa>,
    dica: Dica,
    historico: Vec<Registro>,
    ultima_analise: Option<Analise>,
    vitorias: u32,
    derrotas: u32,
    empates: u32,
}

const COR_OTIMA: egui::Color32 = egui::Color32::from_rgb(46, 160, 67);
const COR_IMPRECISA: egui::Color32 = egui::Color32::from_rgb(210, 150, 20);
const COR_ERRO: egui::Color32 = egui::Color32::from_rgb(210, 60, 60);
const COR_SUGESTAO: egui::Color32 = egui::Color32::from_rgb(60, 110, 190);

fn cor(q: Qualidade) -> egui::Color32 {
    match q {
        Qualidade::Otima => COR_OTIMA,
        Qualidade::Imprecisa => COR_IMPRECISA,
        Qualidade::Erro => COR_ERRO,
    }
}

fn cor_robo(estado: EstadoRobo, visuals: &egui::Visuals) -> egui::Color32 {
    match estado {
        EstadoRobo::Ocioso => visuals.weak_text_color(),
        EstadoRobo::Pensando => COR_SUGESTAO,
        EstadoRobo::Avaliado(q) => cor(q),
        EstadoRobo::Indisponivel => COR_ERRO,
    }
}

fn desenhar_robo(ui: &mut egui::Ui, estado: EstadoRobo) {
    let (rect, _resposta) = ui.allocate_exact_size(egui::vec2(84.0, 84.0), egui::Sense::hover());
    let pintor = ui.painter();
    let cor_estado = cor_robo(estado, ui.visuals());
    let contorno = ui.visuals().widgets.noninteractive.fg_stroke.color;
    let cabeca =
        egui::Rect::from_center_size(rect.center() + egui::vec2(0.0, 4.0), egui::vec2(58.0, 46.0));

    let base_antena = cabeca.center_top();
    let ponta_antena = base_antena + egui::vec2(0.0, -14.0);
    pintor.line_segment(
        [base_antena, ponta_antena],
        egui::Stroke::new(2.0_f32, contorno),
    );
    pintor.circle_filled(ponta_antena, 4.0, cor_estado);

    pintor.rect_filled(cabeca, 12, ui.visuals().extreme_bg_color);
    pintor.rect_stroke(
        cabeca,
        12,
        egui::Stroke::new(1.5_f32, contorno),
        egui::StrokeKind::Outside,
    );
    pintor.circle_filled(cabeca.left_center(), 4.0, contorno);
    pintor.circle_filled(cabeca.right_center(), 4.0, contorno);

    let visor = egui::Rect::from_center_size(
        cabeca.center() + egui::vec2(0.0, -4.0),
        egui::vec2(38.0, 16.0),
    );
    pintor.rect_filled(visor, 8, cor_estado.gamma_multiply(0.25));
    let x_olhos = [visor.center().x - 9.0, visor.center().x + 9.0];
    let olhos_em_x = matches!(
        estado,
        EstadoRobo::Indisponivel | EstadoRobo::Avaliado(Qualidade::Erro)
    );
    if olhos_em_x {
        for x in x_olhos {
            let olho = egui::pos2(x, visor.center().y);
            pintor.line_segment(
                [olho + egui::vec2(-4.0, -4.0), olho + egui::vec2(4.0, 4.0)],
                egui::Stroke::new(2.0_f32, cor_estado),
            );
            pintor.line_segment(
                [olho + egui::vec2(-4.0, 4.0), olho + egui::vec2(4.0, -4.0)],
                egui::Stroke::new(2.0_f32, cor_estado),
            );
        }
    } else {
        let raio = if estado == EstadoRobo::Pensando {
            let fase = ui.input(|i| i.time * 4.0).sin() as f32 * 0.5 + 0.5;
            ui.ctx().request_repaint();
            2.0 + 2.0 * fase
        } else {
            3.5
        };
        for x in x_olhos {
            pintor.circle_filled(egui::pos2(x, visor.center().y), raio, cor_estado);
        }
    }

    let boca_y = cabeca.center().y + 13.0;
    let cx = cabeca.center().x;
    match estado {
        EstadoRobo::Avaliado(Qualidade::Otima) => {
            pintor.line_segment(
                [
                    egui::pos2(cx - 9.0, boca_y - 2.0),
                    egui::pos2(cx, boca_y + 3.0),
                ],
                egui::Stroke::new(2.0_f32, cor_estado),
            );
            pintor.line_segment(
                [
                    egui::pos2(cx, boca_y + 3.0),
                    egui::pos2(cx + 9.0, boca_y - 2.0),
                ],
                egui::Stroke::new(2.0_f32, cor_estado),
            );
        }
        EstadoRobo::Avaliado(Qualidade::Erro) | EstadoRobo::Indisponivel => {
            pintor.line_segment(
                [
                    egui::pos2(cx - 9.0, boca_y + 3.0),
                    egui::pos2(cx, boca_y - 2.0),
                ],
                egui::Stroke::new(2.0_f32, cor_estado),
            );
            pintor.line_segment(
                [
                    egui::pos2(cx, boca_y - 2.0),
                    egui::pos2(cx + 9.0, boca_y + 3.0),
                ],
                egui::Stroke::new(2.0_f32, cor_estado),
            );
        }
        _ => {
            pintor.line_segment(
                [egui::pos2(cx - 7.0, boca_y), egui::pos2(cx + 7.0, boca_y)],
                egui::Stroke::new(2.0_f32, contorno),
            );
        }
    }
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (tx_ia, rx_ia) = mpsc::channel();

        App {
            estado: Estado::Menu,
            modo: Modo::Manual,
            analisar: true,
            jogo: Jogo::new(),
            aviso: None,
            status_rede: String::new(),
            comandos: None,
            eventos: None,
            ia: ServicoIa::new(tx_ia, cc.egui_ctx.clone()),
            respostas_ia: rx_ia,
            dica: Dica::Nenhuma,
            historico: Vec::new(),
            ultima_analise: None,
            vitorias: 0,
            derrotas: 0,
            empates: 0,
        }
    }

    fn entrar_na_fila(&mut self, ctx: &egui::Context) {
        let (tx_comandos, rx_comandos) = tokio::sync::mpsc::unbounded_channel();
        let (tx_eventos, rx_eventos) = mpsc::channel();
        let ctx_rede = ctx.clone();
        let ctx_erro = ctx.clone();
        let tx_erro = tx_eventos.clone();

        std::thread::spawn(move || {
            let runtime = tokio::runtime::Runtime::new().expect("Runtime do tokio");
            if let Err(erro) = runtime.block_on(rede::executar(rx_comandos, tx_eventos, ctx_rede)) {
                eprintln!("Erro na rede: {erro}");
                let _ = tx_erro.send(EventoRede::Erro(format!("Erro na rede: {erro}")));
                ctx_erro.request_repaint();
            }
        });

        self.comandos = Some(tx_comandos);
        self.eventos = Some(rx_eventos);
        self.estado = Estado::AguardandoOponente;
    }

    fn meu_simbolo(&self) -> Option<Simbolo> {
        match self.estado {
            Estado::Jogando { meu_simbolo } => Some(meu_simbolo),
            _ => None,
        }
    }

    fn minha_vez(&self) -> bool {
        self.meu_simbolo() == Some(self.jogo.vez) && self.jogo.resultado.is_none()
    }

    fn chave_posicao(&self) -> u64 {
        let jogadas = self.jogo.tabuleiro.iter().filter(|c| c.is_some()).count() as u64;
        ((self.jogo.partida as u64) << 8) | jogadas
    }

    fn limpar_partida(&mut self) {
        self.historico.clear();
        self.ultima_analise = None;
        self.dica = Dica::Nenhuma;
        self.aviso = None;
    }

    fn aplicar_jogada(&mut self, posicao: usize, simbolo: Simbolo) -> bool {
        let antes = self.jogo.tabuleiro;
        let minha = Some(simbolo) == self.meu_simbolo();

        let (sugestao_ia, qualidade_ia) = match (&self.dica, minha) {
            (
                Dica::Pronta {
                    posicao: p,
                    verificacao,
                    ..
                },
                true,
            ) => (
                Some(p.unwrap_or(usize::MAX)),
                verificacao.as_ref().map(|a| a.qualidade),
            ),
            _ => (None, None),
        };

        if !self.jogo.jogar(posicao, simbolo) {
            return false;
        }

        let analise = analise::analisar_jogada(&antes, posicao, simbolo);
        if minha {
            self.ultima_analise = Some(analise.clone());
        }
        self.historico.push(Registro {
            numero: self.historico.len() + 1,
            simbolo,
            posicao,
            analise,
            sugestao_ia,
            qualidade_ia,
        });
        self.dica = Dica::Nenhuma;

        if let (Some(meu), Some(resultado)) = (self.meu_simbolo(), self.jogo.resultado) {
            match resultado {
                Resultado::Vitoria(v) if v == meu => self.vitorias += 1,
                Resultado::Vitoria(_) => self.derrotas += 1,
                Resultado::Empate => self.empates += 1,
            }
        }
        true
    }

    fn processar_eventos(&mut self) {
        let Some(eventos) = &self.eventos else { return };
        let recebidos: Vec<EventoRede> = eventos.try_iter().collect();

        for evento in recebidos {
            match evento {
                EventoRede::OponenteConectado { sou_x } => {
                    let meu_simbolo = if sou_x { Simbolo::X } else { Simbolo::O };
                    self.estado = Estado::Jogando { meu_simbolo };
                    self.jogo.reiniciar();
                    self.limpar_partida();
                }

                EventoRede::OponenteDesconectado => {
                    self.estado = Estado::AguardandoOponente;
                    self.jogo.reiniciar();
                    self.limpar_partida();
                    self.aviso = Some("O oponente se desconectou.".to_string());
                }

                EventoRede::MensagemRecebida(Mensagem::Jogada { posicao }) => {
                    if let Some(meu) = self.meu_simbolo() {
                        if !self.aplicar_jogada(posicao as usize, meu.oposto()) {
                            self.aviso =
                                Some(format!("Jogada inválida recebida (casa {posicao})."));
                        }
                    }
                }

                EventoRede::MensagemRecebida(Mensagem::NovaPartida { partida }) => {
                    if partida > self.jogo.partida {
                        self.jogo.nova_partida(partida);
                        self.limpar_partida();
                    }
                }

                EventoRede::Status(texto) => self.status_rede = texto,

                EventoRede::Erro(texto) => self.aviso = Some(texto),
            }
        }
    }

    fn processar_respostas_ia(&mut self) {
        let respostas: Vec<RespostaIa> = self.respostas_ia.try_iter().collect();
        for resposta in respostas {
            let Dica::Carregando { chave } = self.dica else {
                continue;
            };
            if resposta.chave != chave {
                continue;
            }
            let Some(meu) = self.meu_simbolo() else {
                continue;
            };

            self.dica = match resposta.resultado {
                Ok(sugestao) => {
                    let verificacao = sugestao
                        .posicao
                        .filter(|&p| self.jogo.tabuleiro[p].is_none())
                        .map(|p| analise::analisar_jogada(&self.jogo.tabuleiro, p, meu));
                    Dica::Pronta {
                        posicao: sugestao.posicao,
                        motivo: sugestao.motivo,
                        verificacao,
                        latencia: resposta.latencia,
                    }
                }
                Err(erro) => Dica::Falhou {
                    erro,
                    plano_b: analise::melhor_jogada(&self.jogo.tabuleiro, meu),
                },
            };
        }
    }

    fn pedir_dica(&mut self) {
        let Some(meu) = self.meu_simbolo() else {
            return;
        };
        let chave = self.chave_posicao();
        self.ia.pedir_sugestao(chave, self.jogo.tabuleiro, meu);
        self.dica = Dica::Carregando { chave };
    }

    fn texto_status(&self) -> String {
        match self.estado {
            Estado::Menu => String::new(),
            Estado::AguardandoOponente => {
                "Na fila: procurando oponente na rede local...".to_string()
            }
            Estado::Jogando { meu_simbolo } => match self.jogo.resultado {
                Some(Resultado::Vitoria(vencedor)) if vencedor == meu_simbolo => {
                    "Você venceu!".to_string()
                }
                Some(Resultado::Vitoria(_)) => "Você perdeu.".to_string(),
                Some(Resultado::Empate) => "Deu velha! Empate.".to_string(),
                None if self.jogo.vazio() => {
                    let numero = self.jogo.partida + 1;
                    if self.jogo.vez == meu_simbolo {
                        format!("Partida {numero}. Você é {meu_simbolo} e joga primeiro!")
                    } else {
                        format!("Partida {numero}. Você é {meu_simbolo}, o oponente começa.")
                    }
                }
                None if self.jogo.vez == meu_simbolo => format!("Sua vez ({meu_simbolo})."),
                None => "Vez do oponente...".to_string(),
            },
        }
    }

    fn estado_robo(&self) -> EstadoRobo {
        if self.modo != Modo::AuxilioIa {
            return EstadoRobo::Ocioso;
        }
        match &self.dica {
            Dica::Nenhuma => EstadoRobo::Ocioso,
            Dica::Carregando { .. } => EstadoRobo::Pensando,
            Dica::Pronta {
                verificacao: Some(a),
                ..
            } => EstadoRobo::Avaliado(a.qualidade),
            Dica::Pronta {
                verificacao: None, ..
            } => EstadoRobo::Indisponivel,
            Dica::Falhou { .. } => EstadoRobo::Indisponivel,
        }
    }

    fn casa_sugerida(&self) -> Option<usize> {
        if !self.minha_vez() {
            return None;
        }
        match &self.dica {
            Dica::Pronta { posicao, .. } => posicao.filter(|&p| self.jogo.tabuleiro[p].is_none()),
            Dica::Falhou { plano_b, .. } => *plano_b,
            _ => None,
        }
    }

    fn desenhar_tabuleiro(&mut self, ui: &mut egui::Ui) {
        let meu_simbolo = self.meu_simbolo();
        let minha_vez = self.minha_vez();
        let sugerida = self.casa_sugerida();
        let mut clicada = None;

        let largura = 3.0 * 90.0 + 2.0 * 6.0;
        ui.horizontal(|ui| {
            ui.add_space(((ui.available_width() - largura) / 2.0).max(0.0));
            egui::Grid::new("tabuleiro")
                .spacing([6.0, 6.0])
                .show(ui, |ui| {
                    for posicao in 0..9 {
                        let texto = match self.jogo.tabuleiro[posicao] {
                            Some(simbolo) => simbolo.to_string(),
                            None => String::new(),
                        };

                        let mut botao = egui::Button::new(egui::RichText::new(texto).size(48.0))
                            .min_size(egui::vec2(90.0, 90.0));
                        if sugerida == Some(posicao) {
                            botao = botao.stroke(egui::Stroke::new(3.0_f32, COR_SUGESTAO));
                        }

                        let pode_jogar = minha_vez && self.jogo.tabuleiro[posicao].is_none();
                        if ui.add(botao).clicked() && pode_jogar {
                            clicada = Some(posicao);
                        }

                        if posicao % 3 == 2 {
                            ui.end_row();
                        }
                    }
                });
        });

        if let (Some(posicao), Some(simbolo)) = (clicada, meu_simbolo) {
            if self.aplicar_jogada(posicao, simbolo) {
                if let Some(comandos) = &self.comandos {
                    let _ = comandos.send(Comando::Publicar(Mensagem::Jogada {
                        posicao: posicao as u8,
                    }));
                }
            }
        }
    }

    fn desenhar_painel_assistente(&mut self, ui: &mut egui::Ui) {
        ui.add_space(16.0);
        ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new("Assistente").strong().size(16.0));
            ui.add_space(10.0);
            desenhar_robo(ui, self.estado_robo());
        });
        ui.add_space(12.0);
        ui.separator();
        ui.add_space(8.0);

        if self.modo != Modo::AuxilioIa {
            ui.label(egui::RichText::new("Modo manual: a IA está desligada.").weak());
            return;
        }
        if !self.minha_vez() {
            ui.label(egui::RichText::new("Aguardando sua vez...").weak());
            return;
        }

        let mut tentar_de_novo = false;
        match &self.dica {
            Dica::Nenhuma => {
                ui.label(egui::RichText::new("Pronto para sugerir a próxima jogada.").weak());
            }
            Dica::Carregando { .. } => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Analisando o tabuleiro...");
                });
            }
            Dica::Pronta {
                posicao,
                motivo,
                verificacao,
                latencia,
            } => {
                let casa = posicao
                    .map(|p| NOMES_CASAS[p].to_string())
                    .unwrap_or_else(|| "casa fora do tabuleiro".to_string());
                ui.label(
                    egui::RichText::new(format!("Sugestão da IA: {casa}"))
                        .strong()
                        .color(COR_SUGESTAO),
                );
                ui.label(motivo);
                match verificacao {
                    Some(a) => {
                        ui.colored_label(
                            cor(a.qualidade),
                            format!(
                                "Verificação (minimax): {}. {}",
                                a.qualidade.rotulo(),
                                a.comentario
                            ),
                        );
                    }
                    None => {
                        let melhor = self
                            .meu_simbolo()
                            .and_then(|s| analise::melhor_jogada(&self.jogo.tabuleiro, s))
                            .map(|p| NOMES_CASAS[p])
                            .unwrap_or("-");
                        ui.colored_label(
                            COR_ERRO,
                            format!(
                                "A IA sugeriu uma casa ocupada ou inválida. Jogada do minimax: {melhor}."
                            ),
                        );
                    }
                }
                ui.label(
                    egui::RichText::new(format!("Resposta em {:.1} s", latencia.as_secs_f32()))
                        .small()
                        .weak(),
                );
            }
            Dica::Falhou { erro, plano_b } => {
                ui.colored_label(COR_ERRO, format!("IA indisponível: {erro}"));
                if let Some(p) = plano_b {
                    ui.label(format!(
                        "Plano B (minimax local): jogar no {}.",
                        NOMES_CASAS[*p]
                    ));
                }
                tentar_de_novo = ui.button("Tentar a IA de novo").clicked();
            }
        }

        if tentar_de_novo {
            self.pedir_dica();
        }
    }

    fn desenhar_analise(&self, ui: &mut egui::Ui) {
        if !self.analisar || self.jogo.resultado.is_some() {
            return;
        }
        if let Some(a) = &self.ultima_analise {
            ui.colored_label(
                cor(a.qualidade),
                format!(
                    "Sua última jogada: {}. {}",
                    a.qualidade.rotulo(),
                    a.comentario
                ),
            );
        }
    }

    fn desenhar_resumo(&self, ui: &mut egui::Ui) {
        let (Some(meu), Some(resultado)) = (self.meu_simbolo(), self.jogo.resultado) else {
            return;
        };

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new("Resumo da partida").strong().size(16.0));
            for linha in analise::resumo(&self.historico, meu, resultado) {
                ui.label(linha);
            }

            egui::CollapsingHeader::new("Jogada a jogada")
                .default_open(false)
                .show(ui, |ui| {
                    for r in &self.historico {
                        let quem = if r.simbolo == meu {
                            "Você"
                        } else {
                            "Adversário"
                        };
                        ui.colored_label(
                            cor(r.analise.qualidade),
                            format!(
                                "{}. {quem} ({}) no {}: {}. {}",
                                r.numero,
                                r.simbolo,
                                NOMES_CASAS[r.posicao],
                                r.analise.qualidade.rotulo(),
                                r.analise.comentario
                            ),
                        );
                    }
                });
        });
    }

    fn desenhar_menu(&mut self, ui: &mut egui::Ui) {
        ui.add_space(24.0);
        ui.label(egui::RichText::new("Como você quer jogar?").size(18.0));
        ui.add_space(12.0);

        let tamanho = egui::vec2(260.0, 48.0);
        let mut escolha = None;
        if ui
            .add(egui::Button::new("Jogar manualmente").min_size(tamanho))
            .clicked()
        {
            escolha = Some(Modo::Manual);
        }
        ui.add_space(8.0);
        if ui
            .add(egui::Button::new("Jogar com auxílio da IA").min_size(tamanho))
            .clicked()
        {
            escolha = Some(Modo::AuxilioIa);
        }
        ui.add_space(12.0);
        ui.checkbox(&mut self.analisar, "Analisar minhas jogadas");
        ui.add_space(16.0);
        ui.label(
            egui::RichText::new(format!("XO Assistant API: {}", self.ia.url()))
                .small()
                .weak(),
        );

        if let Some(modo) = escolha {
            self.modo = modo;
            self.entrar_na_fila(ui.ctx());
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.processar_eventos();
        self.processar_respostas_ia();

        if self.modo == Modo::AuxilioIa && self.minha_vez() && matches!(self.dica, Dica::Nenhuma) {
            self.pedir_dica();
        }

        let em_partida = matches!(self.estado, Estado::Jogando { .. });
        if em_partida {
            egui::SidePanel::right("painel_assistente")
                .resizable(false)
                .exact_width(230.0)
                .show(ctx, |ui| self.desenhar_painel_assistente(ui));
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.heading("Jogo da Velha P2P");

                    if matches!(self.estado, Estado::Menu) {
                        self.desenhar_menu(ui);
                        return;
                    }

                    ui.add_space(4.0);
                    ui.label(format!(
                        "Vitórias: {} | Derrotas: {} | Empates: {}",
                        self.vitorias, self.derrotas, self.empates
                    ));
                    ui.horizontal(|ui| {
                        let mut com_ia = self.modo == Modo::AuxilioIa;
                        if ui.checkbox(&mut com_ia, "Auxílio da IA").changed() {
                            self.modo = if com_ia {
                                Modo::AuxilioIa
                            } else {
                                Modo::Manual
                            };
                            self.dica = Dica::Nenhuma;
                        }
                        ui.checkbox(&mut self.analisar, "Analisar jogadas");
                    });
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(self.texto_status()).size(18.0));

                    if matches!(self.estado, Estado::AguardandoOponente)
                        && !self.status_rede.is_empty()
                    {
                        ui.label(egui::RichText::new(&self.status_rede).small().weak());
                    }

                    ui.add_space(12.0);
                    self.desenhar_tabuleiro(ui);
                    ui.add_space(12.0);

                    self.desenhar_analise(ui);

                    if em_partida && self.jogo.resultado.is_some() {
                        self.desenhar_resumo(ui);
                        ui.add_space(8.0);
                        if ui.button("Nova partida").clicked() {
                            let proxima = self.jogo.partida + 1;
                            self.jogo.nova_partida(proxima);
                            self.limpar_partida();
                            if let Some(comandos) = &self.comandos {
                                let _ = comandos.send(Comando::Publicar(Mensagem::NovaPartida {
                                    partida: proxima,
                                }));
                            }
                        }
                    }

                    if let Some(aviso) = &self.aviso {
                        ui.add_space(8.0);
                        ui.colored_label(egui::Color32::RED, aviso);
                    }
                });
            });
        });
    }
}

fn main() -> eframe::Result<()> {
    dotenvy::dotenv().ok();

    let opcoes = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([700.0, 640.0])
            .with_min_inner_size([560.0, 480.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Jogo da Velha P2P",
        opcoes,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}
