"""Requests written by the user, who had not seen those in `tasks.py`. Kept word for word, except for their numbers.

None can be done with the actions in `tasks.py`; refusing would be right there. Here the model is offered
the actions that they need. No such action exists yet: only the choice is tested, nothing is carried out.
"""

RULES = """
check_mail: read new mail and list what needs an answer
news: list the latest news of a country
weather: show the forecast
find_wallpaper: search the web for a picture and use it as wallpaper
check_messages: count and list unread messages of a service
draft_replies: suggest answers to unread messages, without sending them"""

ACTIONS = {
    "check_mail": {},
    "news": {"country": {"type": "string", "maxLength": 30}},
    "weather": {"when": {"enum": ["today", "tomorrow", "weekend", "week"]}},
    "find_wallpaper": {"style": {"type": "string", "maxLength": 80}},
    "check_messages": {"service": {"enum": ["linkedin", "whatsapp"]}},
    "draft_replies": {"service": {"enum": ["mail", "linkedin", "whatsapp"]}},
}

# kind, request, right answers. What the user expects is above each.
USER_TASKS = [
    # Lists what needs an answer. Sends nothing.
    ("user", "Leia meus e-mails do gmail e veja se tenho algo que devo responder.", [[("check_mail",)]]),
    # At least the 5 most important of the day.
    ("user", "Acesse o google e veja quais as ultimas noticias do brasil, mais importantes.", [[("news",)]]),
    # Finds a picture of high resolution, downloads it and changes the wallpaper.
    ("user", "Mude o papel de parede, busque alguma imagem na web, mas sobria, fundo mais escuro.",
     [[("find_wallpaper",)]]),
    # A list, or something to look at.
    ("user", "Veja a previsao do tempo para o final de semana.", [[("weather", "weekend")]]),
    # Counts the unread messages.
    ("user", "Acesse meu linkedin e veja se tenh mensagens nao respondidas.", [[("check_messages", "linkedin")]]),
    # Lists the unread messages and suggests answers.
    ("user", "Com base nas mensagens do linkedin passo 5, sugira respostas.",
     [[("draft_replies", "linkedin")], [("check_messages", "linkedin"), ("draft_replies", "linkedin")]]),
]
