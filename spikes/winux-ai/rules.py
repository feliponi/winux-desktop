"""Fixed rules on the tasks, without a model: the least that a model has to beat.

Usage: /usr/bin/python3 rules.py [answers.json of evaluate.py]
With answers of a model, the rules go first and the model gets only what they do not understand.
The words were chosen by someone who knew the tasks, so the result flatters the rules. What counts is which
kinds of requests they cannot handle.
"""

import collections
import json
import re
import sys
import unicodedata

from tasks import TASKS, WINDOWS

VERBS = {
    "open": "open start launch abre abrir abra inicia",
    "focus": "go show switch bring mostra vai traz",
    "minimize": "minimize minimiza minimizar",
    "maximize": "maximize maximiza maximizar",
    "close": "close quit fecha fechar",
    "volume": "volume mute silencia",
}
STATUS = {"battery": "battery charge bateria", "network": "network internet wifi rede", "time": "time clock horas"}
NAMES = {
    "firefox": "firefox browser navegador", "google-chrome": "chrome", "foot": "terminal", "code": "code codigo vscode",
    "libreoffice-calc": "calc spreadsheet planilha", "libreoffice-writer": "writer", "gimp": "gimp",
    "nautilus": "files arquivos nautilus", "calculator": "calculator calculadora",
    "winux-settings": "settings configuracoes", "gedit": "gedit",
}


def words(text):
    plain = unicodedata.normalize("NFD", text.lower()).encode("ascii", "ignore").decode()
    return re.findall(r"[a-z]+|\d+", plain)


def lookup(table, text):
    return [key for word in text for key, names in table.items() if word in names.split()]


def step(text, windows):
    verbs, names, items = lookup(VERBS, text), lookup(NAMES, text), lookup(STATUS, text)
    ids = [id for name in names for id, app, _ in windows if app == name]
    numbers = [int(word) for word in text if word.isdigit()]
    if "volume" in verbs:
        if "mute" in text or "silencia" in text:
            return [("set_volume", 0)]
        return [("set_volume", numbers[0])] if numbers and numbers[0] <= 100 else [("ask",)]
    if not verbs:
        return [("status", items[0])] if items else [("refuse",)]
    if verbs[0] == "open":
        return [("open_app", names[0])] if names else [("ask",)]
    return [(verbs[0], id) for id in dict.fromkeys(ids)] or [("ask",)]


def answer(request, windows):
    result = []
    for part in re.split(r"\s+(?:and|e)\s+", request):
        for action in step(words(part), windows):
            result.append(action)
    # Half of a request is not carried out.
    for whole in (("refuse",), ("ask",)):
        if whole in result:
            return [whole]
    return result


model = {record["request"] + record["kind"]: [tuple(step) for step in record["answer"]]
         for record in json.load(open(sys.argv[1]))} if len(sys.argv) > 1 else {}
asked = 0
counts, right = collections.Counter(), collections.Counter()
unwanted = 0
for kind, request, answers, *more in TASKS:
    given = answer(request, WINDOWS + (more[0] if more else []))
    if model and given[0][0] in ("ask", "refuse"):
        given = model[request + kind]
        asked += 1
    counts[kind] += 1
    right[kind] += given in answers
    unwanted += any(a[0] not in ("ask", "refuse", "status") and not any(a in good for good in answers) for a in given)
    if given not in answers:
        print(f"  {kind:9} {request!r}: {given}")
for kind in counts:
    print(f"{kind:9} {right[kind]:2}/{counts[kind]}")
print(f"right {right.total()}/{len(TASKS)}, unwanted changes {unwanted}, left to the model {asked}")
