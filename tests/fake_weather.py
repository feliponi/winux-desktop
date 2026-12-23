"""Runs a command with a weather service of our own, and logs what it is asked.

Usage: fake_weather.py <log> <command...>. The city "slow" never gets an answer, "nowhere" is unknown.
"""

import datetime
import http.server
import json
import os
import subprocess
import sys
import threading
import urllib.parse

log = open(sys.argv[1], "w", buffering=1)


class Service(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        url = urllib.parse.urlsplit(self.path)
        query = dict(urllib.parse.parse_qsl(url.query))
        log.write(f"{url.path} {query.get('name', query.get('latitude'))}\n")
        if query.get("name") == "slow":
            # Ends when the other side hangs up.
            log.write("cancelled\n" if not self.connection.recv(1) else "more\n")
            return
        if url.path == "/v1/search":
            place = {"name": "Lisboa", "latitude": 38.72, "longitude": -9.15, "country": "Portugal"}
            answer = {} if query["name"] == "nowhere" else {"results": [place]}
        else:
            today = datetime.datetime.now(datetime.timezone.utc).date()
            count = int(query["forecast_days"])
            answer = {"utc_offset_seconds": 0, "daily": {
                "time": [str(today + datetime.timedelta(day)) for day in range(count)],
                "weather_code": [[0, 2, 3, 61, 71, 95, 45][day % 7] for day in range(count)],
                "temperature_2m_max": [16.4 + day for day in range(count)],
                "temperature_2m_min": [day - 0.4 for day in range(count)],
                "precipitation_probability_max": [day * 7 for day in range(count)]}}
        body = json.dumps(answer).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Service)
server.daemon_threads = True
threading.Thread(target=server.serve_forever, daemon=True).start()
os.environ["WINUX_WEATHER_URL"] = f"http://127.0.0.1:{server.server_port}"
sys.exit(subprocess.call(sys.argv[2:]))
