//! Análise determinística das jogadas (minimax).
//!
//! O jogo da velha é um jogo resolvido: com jogo perfeito dos dois lados ele
//! sempre empata. Por isso o minimax é usado como "fonte da verdade" para:
//! - classificar cada jogada (ótima / imprecisa / erro);
//! - verificar se a sugestão da IA (LLM) é realmente boa;
//! - montar o resumo pós-partida;
//! - servir de plano B quando a XO Assistant API estiver fora do ar.

use crate::jogo::{LINHAS, Resultado, Simbolo};

pub type Tabuleiro = [Option<Simbolo>; 9];

pub const NOMES_CASAS: [&str; 9] = [
    "canto superior esquerdo",
    "meio de cima",
    "canto superior direito",
    "meio da esquerda",
    "centro",
    "meio da direita",
    "canto inferior esquerdo",
    "meio de baixo",
    "canto inferior direito",
];

/// Resultado esperado da partida, do ponto de vista de quem joga.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Desfecho {
    Derrota,
    Empate,
    Vitoria,
}

impl Desfecho {
    fn de(valor: i8) -> Self {
        match valor {
            v if v > 0 => Desfecho::Vitoria,
            0 => Desfecho::Empate,
            _ => Desfecho::Derrota,
        }
    }

    pub fn texto(self) -> &'static str {
        match self {
            Desfecho::Derrota => "derrota",
            Desfecho::Empate => "empate",
            Desfecho::Vitoria => "vitória",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Qualidade {
    Otima,
    Imprecisa,
    Erro,
}

impl Qualidade {
    pub fn rotulo(self) -> &'static str {
        match self {
            Qualidade::Otima => "Ótima",
            Qualidade::Imprecisa => "Imprecisa",
            Qualidade::Erro => "Erro",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Analise {
    pub qualidade: Qualidade,
    pub comentario: String,
}

/// Uma jogada registrada no histórico da partida.
#[derive(Clone, Debug)]
pub struct Registro {
    pub numero: usize,
    pub simbolo: Simbolo,
    pub posicao: usize,
    pub analise: Analise,
    /// Casa que a IA sugeriu para esta jogada (só nas jogadas do próprio jogador).
    pub sugestao_ia: Option<usize>,
    /// Qualidade da sugestão da IA segundo o minimax (`None` = casa inválida/ocupada).
    pub qualidade_ia: Option<Qualidade>,
}

pub fn vencedor(t: &Tabuleiro) -> Option<Simbolo> {
    for [a, b, c] in LINHAS {
        if let Some(s) = t[a] {
            if t[b] == Some(s) && t[c] == Some(s) {
                return Some(s);
            }
        }
    }
    None
}

fn livres(t: &Tabuleiro) -> impl Iterator<Item = usize> + '_ {
    (0..9).filter(move |&i| t[i].is_none())
}

/// Valor da posição para `vez` (quem vai jogar agora).
/// > 0: vitória garantida (quanto maior, mais rápida); 0: empate; < 0: derrota.
fn negamax(t: &mut Tabuleiro, vez: Simbolo, profundidade: i8) -> i8 {
    if vencedor(t).is_some() {
        // Quem acabou de jogar (o adversário de `vez`) completou uma linha.
        return profundidade - 10;
    }
    if t.iter().all(Option::is_some) {
        return 0;
    }

    let mut melhor = i8::MIN;
    for i in 0..9 {
        if t[i].is_none() {
            t[i] = Some(vez);
            let valor = -negamax(t, vez.oposto(), profundidade + 1);
            t[i] = None;
            melhor = melhor.max(valor);
        }
    }
    melhor
}

/// Valor (para `vez`) de jogar na casa `pos`.
pub fn valor_jogada(t: &Tabuleiro, pos: usize, vez: Simbolo) -> i8 {
    let mut copia = *t;
    copia[pos] = Some(vez);
    -negamax(&mut copia, vez.oposto(), 1)
}

/// Casas em que `s` vence imediatamente.
pub fn ameacas(t: &Tabuleiro, s: Simbolo) -> Vec<usize> {
    livres(t)
        .filter(|&i| {
            let mut copia = *t;
            copia[i] = Some(s);
            vencedor(&copia) == Some(s)
        })
        .collect()
}

/// Melhor jogada segundo o minimax (desempate: centro > cantos > meios).
pub fn melhor_jogada(t: &Tabuleiro, vez: Simbolo) -> Option<usize> {
    let preferencia = |i: usize| match i {
        4 => 2,
        0 | 2 | 6 | 8 => 1,
        _ => 0,
    };
    livres(t).max_by_key(|&i| (valor_jogada(t, i, vez), preferencia(i)))
}

/// Casa onde `s` criaria duas ameaças ao mesmo tempo (garfo), se existir.
fn garfo(t: &Tabuleiro, s: Simbolo) -> Option<usize> {
    livres(t).find(|&i| {
        let mut copia = *t;
        copia[i] = Some(s);
        ameacas(&copia, s).len() >= 2
    })
}

pub fn listar_casas(casas: &[usize]) -> String {
    let nomes: Vec<&str> = casas.iter().take(3).map(|&i| NOMES_CASAS[i]).collect();
    match nomes.len() {
        0 => String::new(),
        1 => nomes[0].to_string(),
        n => format!("{} ou {}", nomes[..n - 1].join(", "), nomes[n - 1]),
    }
}

/// Analisa a jogada de `vez` na casa `pos`, a partir do tabuleiro `antes`.
pub fn analisar_jogada(antes: &Tabuleiro, pos: usize, vez: Simbolo) -> Analise {
    if pos >= 9 || antes[pos].is_some() {
        return Analise {
            qualidade: Qualidade::Erro,
            comentario: "Casa inválida ou já ocupada.".to_string(),
        };
    }

    let valores: Vec<(usize, i8)> = livres(antes)
        .map(|i| (i, valor_jogada(antes, i, vez)))
        .collect();
    let melhor_possivel = valores
        .iter()
        .map(|&(_, v)| Desfecho::de(v))
        .max()
        .unwrap_or(Desfecho::Empate);
    let valor = valores
        .iter()
        .find(|&&(i, _)| i == pos)
        .map(|&(_, v)| v)
        .unwrap_or(0);
    let depois = Desfecho::de(valor);
    let melhores: Vec<usize> = valores
        .iter()
        .filter(|&&(_, v)| Desfecho::de(v) == melhor_possivel)
        .map(|&(i, _)| i)
        .collect();

    let mut depois_t = *antes;
    depois_t[pos] = Some(vez);
    let minhas_vitorias = ameacas(antes, vez);
    let ameacas_adversario = ameacas(antes, vez.oposto());

    let qualidade = if depois == melhor_possivel {
        Qualidade::Otima
    } else if depois == Desfecho::Derrota {
        Qualidade::Erro
    } else {
        Qualidade::Imprecisa
    };

    let comentario = if qualidade == Qualidade::Otima {
        if vencedor(&depois_t) == Some(vez) {
            "Jogada vencedora: completou a linha.".to_string()
        } else if melhor_possivel == Desfecho::Derrota {
            if ameacas_adversario.len() >= 2 {
                "A partida já estava perdida: o adversário tinha duas ameaças ao mesmo tempo."
                    .to_string()
            } else {
                "A partida já estava perdida: com jogo perfeito, o adversário vence de qualquer jeito."
                    .to_string()
            }
        } else if ameacas_adversario.contains(&pos) {
            "Bloqueou a vitória imediata do adversário.".to_string()
        } else {
            match ameacas(&depois_t, vez).len() {
                n if n >= 2 => {
                    "Criou duas ameaças ao mesmo tempo (garfo): o adversário só consegue bloquear uma."
                        .to_string()
                }
                1 => "Criou uma ameaça de vitória e obriga o adversário a responder.".to_string(),
                _ if melhor_possivel == Desfecho::Vitoria => {
                    "Mantém a vitória garantida.".to_string()
                }
                _ => "Boa jogada: mantém a partida equilibrada.".to_string(),
            }
        }
    } else {
        let motivo = if !minhas_vitorias.is_empty() {
            format!(
                "Havia vitória imediata no {}.",
                NOMES_CASAS[minhas_vitorias[0]]
            )
        } else if !ameacas_adversario.is_empty() && !ameacas_adversario.contains(&pos) {
            format!(
                "Não bloqueou a ameaça do adversário no {}.",
                NOMES_CASAS[ameacas_adversario[0]]
            )
        } else if let Some(casa) = garfo(&depois_t, vez.oposto()) {
            format!(
                "Permite que o adversário crie duas ameaças de uma vez jogando no {}.",
                NOMES_CASAS[casa]
            )
        } else {
            format!(
                "Essa jogada muda o resultado esperado de {} para {}.",
                melhor_possivel.texto(),
                depois.texto()
            )
        };
        format!("{motivo} Melhor seria: {}.", listar_casas(&melhores))
    };

    Analise {
        qualidade,
        comentario,
    }
}

/// Resumo pós-partida montado a partir do histórico analisado.
pub fn resumo(historico: &[Registro], meu: Simbolo, resultado: Resultado) -> Vec<String> {
    let mut linhas = Vec::new();

    linhas.push(match resultado {
        Resultado::Vitoria(s) if s == meu => "Resultado: você venceu.".to_string(),
        Resultado::Vitoria(_) => "Resultado: você perdeu.".to_string(),
        Resultado::Empate => "Resultado: empate (deu velha).".to_string(),
    });

    let contar = |s: Simbolo| {
        let mut c = [0; 3];
        for r in historico.iter().filter(|r| r.simbolo == s) {
            c[r.analise.qualidade as usize] += 1;
        }
        c
    };
    let [o, i, e] = contar(meu);
    linhas.push(format!(
        "Suas jogadas: {o} ótima(s), {i} imprecisa(s), {e} erro(s)."
    ));
    let [o, i, e] = contar(meu.oposto());
    linhas.push(format!(
        "Jogadas do adversário: {o} ótima(s), {i} imprecisa(s), {e} erro(s)."
    ));

    let primeiro_deslize = |s: Simbolo| {
        historico
            .iter()
            .find(|r| r.simbolo == s && r.analise.qualidade != Qualidade::Otima)
    };

    match (primeiro_deslize(meu), primeiro_deslize(meu.oposto())) {
        (None, None) => linhas.push(
            "Ninguém errou. Com jogo perfeito dos dois lados, o jogo da velha sempre empata."
                .to_string(),
        ),
        (meu_deslize, deslize_adv) => {
            if let Some(r) = deslize_adv {
                let aproveitou = matches!(resultado, Resultado::Vitoria(s) if s == meu);
                linhas.push(format!(
                    "Chance criada pelo adversário na jogada {} ({}). {}",
                    r.numero,
                    NOMES_CASAS[r.posicao],
                    if aproveitou {
                        "Você aproveitou."
                    } else {
                        "Você não aproveitou essa chance."
                    }
                ));
            }
            if let Some(r) = meu_deslize {
                linhas.push(format!(
                    "Ponto a melhorar, jogada {} ({}): {}",
                    r.numero, NOMES_CASAS[r.posicao], r.analise.comentario
                ));
            }
        }
    }

    let com_ia: Vec<&Registro> = historico
        .iter()
        .filter(|r| r.simbolo == meu && r.sugestao_ia.is_some())
        .collect();
    if !com_ia.is_empty() {
        let seguiu = com_ia
            .iter()
            .filter(|r| r.sugestao_ia == Some(r.posicao))
            .count();
        let ia_otimas = com_ia
            .iter()
            .filter(|r| r.qualidade_ia == Some(Qualidade::Otima))
            .count();
        let ia_invalidas = com_ia.iter().filter(|r| r.qualidade_ia.is_none()).count();
        let mut texto = format!(
            "Auxílio da IA: {} sugestão(ões), você seguiu {}. Segundo o minimax, {} eram ótimas",
            com_ia.len(),
            seguiu,
            ia_otimas
        );
        if ia_invalidas > 0 {
            texto.push_str(&format!(" e {ia_invalidas} apontavam para casa ocupada"));
        }
        texto.push('.');
        linhas.push(texto);
    }

    linhas
}

#[cfg(test)]
mod testes {
    use super::*;
    use Simbolo::{O, X};

    fn tab(casas: &[(usize, Simbolo)]) -> Tabuleiro {
        let mut t = [None; 9];
        for &(i, s) in casas {
            t[i] = Some(s);
        }
        t
    }

    #[test]
    fn tabuleiro_vazio_e_empate() {
        let t = [None; 9];
        for i in 0..9 {
            assert_eq!(valor_jogada(&t, i, X), 0);
        }
    }

    #[test]
    fn exemplo_do_erik_jogada_boa_motivo_errado() {
        // O no centro, X no canto inferior direito, vez do X; IA sugeriu (2,0) = casa 6.
        let t = tab(&[(4, O), (8, X)]);
        let a = analisar_jogada(&t, 6, X);
        assert_eq!(a.qualidade, Qualidade::Otima);
        // O motivo real é a ameaça na linha de baixo (casa 7), não "diagonal principal".
        assert!(a.comentario.contains("ameaça"), "{}", a.comentario);
        assert_eq!(ameacas(&tab(&[(4, O), (8, X), (6, X)]), X), vec![7]);
    }

    #[test]
    fn nao_bloquear_e_erro() {
        let t = tab(&[(0, O), (1, O), (4, X), (8, X)]);
        // X tem vitória? 0-4-8 não (0 é O). X precisa bloquear 2.
        let a = analisar_jogada(&t, 6, X);
        assert_eq!(a.qualidade, Qualidade::Erro);
        assert!(a.comentario.contains("Não bloqueou"), "{}", a.comentario);
        assert_eq!(analisar_jogada(&t, 2, X).qualidade, Qualidade::Otima);
    }

    #[test]
    fn canto_contra_cantos_opostos_permite_garfo() {
        // X nos cantos opostos, O no centro: O precisa jogar num meio.
        let t = tab(&[(0, X), (8, X), (4, O)]);
        assert_eq!(analisar_jogada(&t, 2, O).qualidade, Qualidade::Erro);
        assert_eq!(analisar_jogada(&t, 1, O).qualidade, Qualidade::Otima);
    }

    #[test]
    fn perder_vitoria_imediata_e_imprecisa() {
        // X pode vencer em 2; jogar em outro lugar ainda empata ou vence mais tarde.
        let t = tab(&[(0, X), (1, X), (3, O), (4, O)]);
        let a = analisar_jogada(&t, 5, X); // bloqueia O mas não vence
        assert_ne!(a.qualidade, Qualidade::Otima);
        assert!(
            a.comentario.contains("vitória imediata"),
            "{}",
            a.comentario
        );
        assert_eq!(melhor_jogada(&t, X), Some(2));
    }
}
