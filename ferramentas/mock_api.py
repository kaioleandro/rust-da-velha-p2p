"""API simulada da XO Assistant API, para testar o cliente sem o cluster.

Aceita GET ou POST em qualquer caminho, com o mesmo corpo da API real, e sempre
sugere a primeira casa livre (de propósito: assim dá para ver a verificação do
minimax apontando sugestões ruins). Espera 1,5 s para imitar a latência do modelo.

Uso:
    python ferramentas/mock_api.py [porta]        # padrão: 18080
    XO_ASSISTANT_URL=http://127.0.0.1:18080/api/assistant/next-move cargo run --release
"""
import json
import sys
import time
from http.server import BaseHTTPRequestHandler, HTTPServer

PORTA = int(sys.argv[1]) if len(sys.argv) > 1 else 18080


class Handler(BaseHTTPRequestHandler):
    def responder(self):
        tamanho = int(self.headers.get("Content-Length", 0))
        corpo = json.loads(self.rfile.read(tamanho) or b"{}")
        sys.stderr.write(f"{self.command} {self.path} {json.dumps(corpo)}\n")

        board = corpo.get("board", [[None] * 3 for _ in range(3)])
        livre = next(
            ((r, c) for r in range(3) for c in range(3) if board[r][c] is None),
            (0, 0),
        )
        time.sleep(1.5)

        saida = json.dumps({
            "recommendedMove": {"row": livre[0], "column": livre[1]},
            "reason": "Resposta simulada: primeira casa livre.",
        }).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(saida)))
        self.end_headers()
        self.wfile.write(saida)

    do_GET = do_POST = responder


if __name__ == "__main__":
    print(f"API simulada em http://127.0.0.1:{PORTA}/api/assistant/next-move")
    HTTPServer(("127.0.0.1", PORTA), Handler).serve_forever()
