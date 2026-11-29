//! Cliente da XO Assistant API (Spring) que consulta o modelo no llamafile.
//!
//! Configuração por variáveis de ambiente:
//! - `XO_ASSISTANT_URL`     (padrão: http://192.168.49.2:30080/api/assistant/next-move)
//! - `XO_ASSISTANT_METHOD`  (padrão: GET, porque o controller atual usa @GetMapping;
//!                           troque para POST quando a API mudar)
//! - `XO_ASSISTANT_TIMEOUT` em segundos (padrão: 60; o modelo roda em CPU)

use std::{
    sync::mpsc::Sender,
    time::{Duration, Instant},
};

use eframe::egui;
use serde::Deserialize;
use serde_json::json;

use crate::analise::Tabuleiro;
use crate::jogo::Simbolo;

const URL_PADRAO: &str = "http://192.168.49.2:30080/api/assistant/next-move";

pub struct RespostaIa {
    /// Identifica para qual posição do tabuleiro a sugestão foi pedida.
    pub chave: u64,
    pub resultado: Result<Sugestao, String>,
    pub latencia: Duration,
}

pub struct Sugestao {
    /// Casa 0..8, ou `None` se a IA devolveu linha/coluna fora do tabuleiro.
    pub posicao: Option<usize>,
    pub motivo: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RespostaApi {
    recommended_move: Movimento,
    reason: String,
}

#[derive(Deserialize)]
struct Movimento {
    row: i64,
    column: i64,
}

pub struct ServicoIa {
    runtime: tokio::runtime::Runtime,
    cliente: reqwest::Client,
    url: String,
    metodo: reqwest::Method,
    tx: Sender<RespostaIa>,
    ctx: egui::Context,
}

impl ServicoIa {
    pub fn new(tx: Sender<RespostaIa>, ctx: egui::Context) -> Self {
        let url = std::env::var("XO_ASSISTANT_URL").unwrap_or_else(|_| URL_PADRAO.to_string());
        let metodo = std::env::var("XO_ASSISTANT_METHOD")
            .ok()
            .and_then(|m| m.to_uppercase().parse().ok())
            .unwrap_or(reqwest::Method::GET);
        let timeout = std::env::var("XO_ASSISTANT_TIMEOUT")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(60);

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("Runtime do tokio para a IA");
        let cliente = reqwest::Client::builder()
            .timeout(Duration::from_secs(timeout))
            .build()
            .expect("Cliente HTTP");

        ServicoIa {
            runtime,
            cliente,
            url,
            metodo,
            tx,
            ctx,
        }
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// Dispara a consulta em segundo plano; a resposta chega pelo canal `tx`.
    pub fn pedir_sugestao(&self, chave: u64, tabuleiro: Tabuleiro, jogador: Simbolo) {
        let cliente = self.cliente.clone();
        let url = self.url.clone();
        let metodo = self.metodo.clone();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();

        self.runtime.spawn(async move {
            let inicio = Instant::now();
            let resultado = consultar(&cliente, metodo, &url, &tabuleiro, jogador).await;
            let _ = tx.send(RespostaIa {
                chave,
                resultado,
                latencia: inicio.elapsed(),
            });
            ctx.request_repaint();
        });
    }
}

/// Converte o tabuleiro para o formato esperado pela API:
/// `[[null, null, null], [null, "O", null], [null, null, "X"]]`.
pub fn corpo_requisicao(tabuleiro: &Tabuleiro, jogador: Simbolo) -> serde_json::Value {
    let board: Vec<Vec<Option<String>>> = (0..3)
        .map(|linha| {
            (0..3)
                .map(|coluna| tabuleiro[linha * 3 + coluna].map(|s| s.to_string()))
                .collect()
        })
        .collect();
    json!({ "board": board, "player": jogador.to_string() })
}

async fn consultar(
    cliente: &reqwest::Client,
    metodo: reqwest::Method,
    url: &str,
    tabuleiro: &Tabuleiro,
    jogador: Simbolo,
) -> Result<Sugestao, String> {
    let resposta = cliente
        .request(metodo, url)
        .json(&corpo_requisicao(tabuleiro, jogador))
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                "A IA demorou demais para responder.".to_string()
            } else if e.is_connect() {
                "Não foi possível conectar à XO Assistant API.".to_string()
            } else {
                format!("Falha na requisição: {e}")
            }
        })?;

    let status = resposta.status();
    if !status.is_success() {
        return Err(format!("A API respondeu com HTTP {status}."));
    }

    let r: RespostaApi = resposta
        .json()
        .await
        .map_err(|e| format!("Resposta da API em formato inesperado: {e}"))?;

    let Movimento { row, column } = r.recommended_move;
    let posicao =
        ((0..3).contains(&row) && (0..3).contains(&column)).then(|| (row * 3 + column) as usize);

    Ok(Sugestao {
        posicao,
        motivo: r.reason,
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn formato_do_corpo_igual_ao_do_erik() {
        let mut t: Tabuleiro = [None; 9];
        t[4] = Some(Simbolo::O);
        t[8] = Some(Simbolo::X);
        let esperado = json!({
            "board": [[null, null, null], [null, "O", null], [null, null, "X"]],
            "player": "X"
        });
        assert_eq!(corpo_requisicao(&t, Simbolo::X), esperado);
    }
}
