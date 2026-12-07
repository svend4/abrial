#!/usr/bin/env python3
"""Пилот, этап 0: хеши строк документа для проверки дрейфа якорей.

Сервер (POST /api/v1/kb/{id}/matrix-graph/drift) получает только хеши строк, текст документа
этот компьютер не покидает. Правило хеша совпадает с пилотной базой: SHA-256 текста строки
в UTF-8 без символов перевода строки, HEX в верхнем регистре; якорь называется line-N
(N считается с единицы).

Только посчитать и показать тело запроса:
  python tools/pilot/anchor_hashes.py --file "C:\\путь\\к\\документу.md" --lines 8,11,12

Посчитать и отправить (ключ берётся из переменной окружения ABRIAL_API_KEY, не из командной строки):
  python tools/pilot/anchor_hashes.py --file "..." --lines 8,11,12 \\
      --rel "00_БАЗА_КОНСОЛИДИРОВАННАЯ/.../12.04.01_Матрица_ночной_поддержки.md" \\
      --kb pilot-night-support-model --row PilotSource --col PilotNorm --send [--mark-stale]

--rel — точное значение поля File в якорях базы. Без --mark-stale проверка только читает базу.
Зависимостей нет, нужна только стандартная библиотека Python 3.8+.
"""

import argparse
import hashlib
import json
import os
import sys
import urllib.error
import urllib.request


def line_hashes(path, numbers):
    """Возвращает {"line-N": "<SHA256>"} для выбранных строк (пустой список — все строки).

    Строки делятся только по "\\n" (с отрезанием "\\r"), а метка BOM в начале файла отбрасывается:
    splitlines() делил бы ещё и по \\v, \\f, \\x1c-\\x1e, \\x85, U+2028/2029, и номера строк в файлах
    из Word сдвигались бы.
    """
    with open(path, "rb") as fh:
        text = fh.read().decode("utf-8-sig")
    lines = [line[:-1] if line.endswith("\r") else line for line in text.split("\n")]
    if lines and lines[-1] == "" and text.endswith("\n"):
        lines.pop()
    picked = numbers or range(1, len(lines) + 1)
    out = {}
    for n in picked:
        if n < 1 or n > len(lines):
            sys.exit(f"строка {n} вне диапазона 1..{len(lines)}")
        out[f"line-{n}"] = hashlib.sha256(lines[n - 1].encode("utf-8")).hexdigest().upper()
    return out


def main():
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8")
    ap = argparse.ArgumentParser(description="Хеши строк документа для проверки дрейфа якорей")
    ap.add_argument("--file", required=True, help="локальный путь к документу")
    ap.add_argument("--lines", default="", help="номера строк через запятую; пусто = все строки")
    ap.add_argument("--rel", help="значение поля File в базе; по умолчанию имя файла")
    ap.add_argument("--server", default="http://127.0.0.1:8001", help="адрес API")
    ap.add_argument("--kb", help="идентификатор рабочего пространства")
    ap.add_argument("--row", help="класс строк матрицы, например PilotSource")
    ap.add_argument("--col", help="класс столбцов матрицы, например PilotNorm")
    ap.add_argument("--send", action="store_true", help="отправить на сервер")
    ap.add_argument("--mark-stale", action="store_true",
                    help="пометить затронутые связи needs_reverification и обновить хеши")
    args = ap.parse_args()

    numbers = [int(x) for x in args.lines.split(",") if x.strip()]
    body = {
        "file": args.rel or os.path.basename(args.file),
        "anchors": line_hashes(args.file, numbers),
        "mark_stale": bool(args.mark_stale),
    }
    if args.row:
        body["row_class"] = args.row
    if args.col:
        body["col_class"] = args.col

    if not args.send:
        print(json.dumps(body, ensure_ascii=False, indent=2))
        return
    if not (args.kb and args.row and args.col):
        sys.exit("для --send нужны --kb, --row и --col")
    key = os.environ.get("ABRIAL_API_KEY")
    if not key:
        sys.exit("задайте ключ в переменной окружения ABRIAL_API_KEY")
    url = f"{args.server.rstrip('/')}/api/v1/kb/{args.kb}/matrix-graph/drift"
    req = urllib.request.Request(
        url,
        data=json.dumps(body).encode("utf-8"),
        method="POST",
        headers={"Content-Type": "application/json", "X-API-Key": key},
    )
    try:
        with urllib.request.urlopen(req) as resp:
            print(resp.read().decode("utf-8"))
    except urllib.error.HTTPError as err:
        print(err.read().decode("utf-8", "replace"), file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
