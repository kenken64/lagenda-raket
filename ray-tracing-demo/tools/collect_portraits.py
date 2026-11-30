"""Collect verified Wikimedia Commons portraits for the people named in history/.

Wikidata's P18 claim links a named person to a Commons file, while P21 supplies
the gallery category. The output records each file page, photographer/artist,
and license alongside the local thumbnail.
Run from any directory: python ray-tracing-demo/tools/collect_portraits.py
"""

from __future__ import annotations

import html
import json
import re
import time
import unicodedata
from datetime import date
from pathlib import Path
from urllib.parse import unquote, urlsplit

import requests

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "history" / "portraits"
MANIFEST = ROOT / "history" / "people.json"
ROSTER = """
Sir George Thomas
Betty Uber
Wong Peng Soon
Eddy Choong
Erland Kops
Rudy Hartono
Liem Swie King
Prakash Padukone
Morten Frost
Li Lingwei
Han Aiping
Susi Susanti
Alan Budikusuma
Bang Soo-hyun
Poul-Erik Høyer Larsen
Taufik Hidayat
Zhang Ning
Lin Dan
Lee Chong Wei
Saina Nehwal
P. V. Sindhu
Carolina Marín
Kento Momota
Nozomi Okuhara
Viktor Axelsen
An Se-young
Kunlavut Vitidsarn
Park Joo-bong
Kim Moon-soo
Gao Ling
Zhang Jun
Cai Yun
Fu Haifeng
Tontowi Ahmad
Liliyana Natsir
Greysia Polii
Apriyani Rahayu
Zheng Siwei
Huang Yaqiong
Chen Qingchen
Jia Yifan
Lee Yang
Wang Chi-lin
Cheah Liek Hou
Leani Ratri Oktila
Qu Zimo
Sarina Satomi
Shi Yuqi
Akane Yamaguchi
Alex Lanier
Thom Gicquel
Delphine Delrue
John Henry Eustace Hart
Sidney Howard Smith
Minoru Yoneyama
Li Ning
Pullela Gopichand
Ratchanok Intanon
Chen Long
Chen Tang Jie
Toh Ee Wei
Dick Sudirman
""".strip().splitlines()

# Search terms for names whose article title uses a different form.
ALIASES = {
    "Sir George Thomas": "George Thomas",
    "P. V. Sindhu": "P. V. Sindhu",
}
QID_OVERRIDES = {
    "Sir George Thomas": "Q1387704",
    "P. V. Sindhu": "Q448360",
    "Wang Chi-lin": "Q15010953",
    "Qu Zimo": "Q85720382",
    "Sidney Howard Smith": None,  # The similarly named Wikidata entry has no verified badminton identity.
}
GENDER_OVERRIDES = {
    # British Library archive: https://searcharchives.bl.uk/catalog/036-002276196
    "John Henry Eustace Hart": "male",
    # Badminton England lists him as the 1900 men's singles champion:
    # https://www.badmintonengland.co.uk/wp-content/uploads/2021/05/Facts-and-Records-as-at-May-2021.pdf
    "Sidney Howard Smith": "male",
}
WIKIDATA_GENDER = {"Q6581097": "male", "Q6581072": "female"}
FILE_OVERRIDES = {
    "Sir George Thomas": "George Alan Thomas 1929.JPG",
    "P. V. Sindhu": "P.V. Sindhu.png",
    "Wang Chi-lin": "Wang Chi-lin portrait (Trimmed).jpg",
    "Qu Zimo": "Qu Zimo at the Paris 2024 Paralympics Badminton Men's Singles WH1 final 01.jpg",
    "Lee Yang": "Lee Yang (badminton player) in 2026.jpg",
    "Pullela Gopichand": "P. Gopichand.jpg",
    "Chen Tang Jie": "Chen Tang Jie at 2023 Taipei Open.jpg",
    "Toh Ee Wei": "Toh Ee Wei.jpg",
}
DESCRIPTIONS = {
    "Sir George Thomas": "English badminton player and Thomas Cup founder",
    "P. V. Sindhu": "Indian badminton player",
    "Wang Chi-lin": "Taiwanese badminton player",
    "Qu Zimo": "Chinese Para badminton player",
}
PHOTO_NOTES = {
    "Betty Uber": "Betty Uber is on the right, congratulating Daphne Young.",
    "Park Joo-bong": "Group photo with Takuro Hoki, Yugo Kobayashi and Tan Kim Her.",
    "Thom Gicquel": "Doubles pair photo with Delphine Delrue.",
    "Delphine Delrue": "Doubles pair photo with Thom Gicquel.",
}
VALID_LICENSES = ("CC BY", "CC0", "Public domain", "PD-")
HEADERS = {"User-Agent": "LagendaRaketHistory/0.1 (educational local app; Wikimedia attribution in history/people.json)"}
SESSION = requests.Session()
SESSION.headers.update(HEADERS)


def get_json(url: str, params: dict) -> dict:
    for attempt in range(4):
        try:
            response = SESSION.get(url, params=params, timeout=30)
            response.raise_for_status()
            return response.json()
        except (requests.RequestException, ValueError):
            if attempt == 3:
                raise
            time.sleep(2 * (attempt + 1))
    raise AssertionError("unreachable")


def clean(value: str) -> str:
    cleaned = " ".join(html.unescape(re.sub(r"<[^>]*>", "", value)).split())
    if cleaned == "Unknown authorUnknown author":
        return "Unknown author"
    return cleaned


def norm(value: str) -> str:
    value = unicodedata.normalize("NFKD", value).casefold()
    return "".join(char for char in value if char.isalnum())


def search_person(name: str) -> tuple[str | None, str, list[str]]:
    query = ALIASES.get(name, name)
    data = get_json("https://www.wikidata.org/w/api.php", {
        "action": "wbsearchentities", "search": query, "language": "en", "format": "json", "limit": 10,
    })
    hits = data.get("search", [])
    if not hits and query != name:
        hits = get_json("https://www.wikidata.org/w/api.php", {
            "action": "wbsearchentities", "search": name, "language": "en", "format": "json", "limit": 10,
        }).get("search", [])
    candidates = [f"{item['id']} {item.get('label','')} — {item.get('description','')}" for item in hits[:5]]
    badminton = [item for item in hits if "badminton" in item.get("description", "").casefold()]
    exact = [item for item in badminton if norm(item.get("label", "")) == norm(name.replace("Sir ", ""))]
    chosen = (exact or badminton or [])[:1]
    if not chosen and name in ("Li Ning", "Minoru Yoneyama"):
        chosen = [item for item in hits if norm(item.get("label", "")) == norm(name)][:1]
    if not chosen:
        return None, "", candidates
    item = chosen[0]
    return item["id"], item.get("description", ""), candidates


def query_people(names: list[str]) -> dict[str, list[dict]]:
    """Resolve exact English labels in a few SPARQL requests instead of 62 API searches."""
    results: dict[str, list[dict]] = {name: [] for name in names}
    for batch in chunks(names, 20):
        quoted = " ".join(json.dumps(ALIASES.get(name, name), ensure_ascii=False) + "@en" for name in batch)
        query = ("SELECT ?queryName ?item ?description ?image ?gender WHERE { "
                 f"VALUES ?queryName {{ {quoted} }} "
                 "?item rdfs:label ?queryName . "
                 "OPTIONAL { ?item schema:description ?description FILTER(LANG(?description)=\"en\") } "
                 "OPTIONAL { ?item wdt:P18 ?image } "
                 "OPTIONAL { ?item wdt:P21 ?gender } }")
        data = get_json("https://query.wikidata.org/sparql", {"query": query, "format": "json"})
        for row in data.get("results", {}).get("bindings", []):
            label = row["queryName"]["value"]
            for name in batch:
                if ALIASES.get(name, name) == label:
                    results[name].append({
                        "qid": row["item"]["value"].rsplit("/", 1)[-1],
                        "description": row.get("description", {}).get("value", ""),
                        "file": unquote(urlsplit(row.get("image", {}).get("value", "")).path.rsplit("/", 1)[-1]),
                        "gender": row.get("gender", {}).get("value", "").rsplit("/", 1)[-1],
                    })
        time.sleep(1)
    return results


def chunks(items: list[str], size: int):
    for start in range(0, len(items), size):
        yield items[start:start + size]


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    people: list[dict] = []
    files: dict[str, str] = {}
    lookup = query_people(ROSTER)
    for index, name in enumerate(ROSTER, 1):
        candidates = lookup[name]
        badminton = [item for item in candidates if "badminton" in item["description"].casefold()]
        if name == "Li Ning":
            badminton = [item for item in candidates if "gymnast" in item["description"].casefold()]
        if name == "Minoru Yoneyama":
            badminton = [item for item in candidates if "business" in item["description"].casefold()]
        chosen = (badminton or (candidates if len(candidates) == 1 else []))[:1]
        item = chosen[0] if chosen else None
        qid = QID_OVERRIDES.get(name, item["qid"] if item else None)
        description = DESCRIPTIONS.get(name, item["description"] if item else "")
        gender = GENDER_OVERRIDES.get(name, WIKIDATA_GENDER.get(item["gender"] if item else ""))
        if gender is None:
            raise ValueError(f"No verified male/female category for {name}")
        if item and item["file"] and qid:
            files[qid] = item["file"]
        if name in FILE_OVERRIDES and qid:
            files[qid] = FILE_OVERRIDES[name]
        people.append({"name": name, "qid": qid, "gender": gender, "description": description,
                       "image": None, "source_url": None, "artist": None,
                       "license": None, "license_url": None, "photo_note": PHOTO_NOTES.get(name),
                       "status": "no_verified_photo",
                       "search_candidates": [f"{hit['qid']} — {hit['description']}" for hit in candidates] if qid is None else []})
        print(f"{index:02}/{len(ROSTER)} {name}: {qid or 'unresolved'}", flush=True)

    imageinfo: dict[str, dict] = {}
    for batch in chunks(list(files.values()), 25):
        data = get_json("https://commons.wikimedia.org/w/api.php", {
            "action": "query", "titles": "|".join("File:" + name for name in batch),
            "prop": "imageinfo", "iiprop": "url|extmetadata", "iiurlwidth": 240,
            "format": "json", "formatversion": 2,
        })
        for page in data.get("query", {}).get("pages", []):
            if page.get("imageinfo"):
                imageinfo[page["title"].removeprefix("File:")] = page["imageinfo"][0]

    for person in people:
        filename = files.get(person["qid"])
        info = imageinfo.get(filename) if filename else None
        if not info:
            continue
        meta = info.get("extmetadata", {})
        license_name = clean(meta.get("LicenseShortName", {}).get("value", ""))
        if not license_name.startswith(VALID_LICENSES):
            person["status"] = "license_not_supported"
            continue
        thumb = info.get("thumburl")
        if not thumb:
            continue
        try:
            response = SESSION.get(thumb, timeout=30)
            response.raise_for_status()
            mime = response.headers.get("Content-Type", "").split(";")[0]
            extension = {"image/jpeg": "jpg", "image/png": "png", "image/webp": "webp"}.get(mime)
            if not extension or len(response.content) > 2_000_000:
                continue
        except requests.RequestException:
            continue
        slug = re.sub(r"[^a-z0-9]+", "-", unicodedata.normalize("NFKD", person["name"]).encode("ascii", "ignore").decode().lower()).strip("-")
        local = f"portraits/{slug}.{extension}"
        (ROOT / "history" / local).write_bytes(response.content)
        person.update({"image": local, "source_url": info.get("descriptionurl"),
                       "artist": clean(meta.get("Artist", {}).get("value", ""))[:250],
                       "license": license_name,
                       "license_url": clean(meta.get("LicenseUrl", {}).get("value", "")),
                       "status": "photo_available"})
    MANIFEST.write_text(json.dumps({"source": "Wikidata P18/P21 + Wikimedia Commons imageinfo; historic gender overrides documented in collection script", "people": people}, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    credits = ["# People photo credits", "", f"Collected {date.today().isoformat()} from Wikimedia Commons. Images are Commons thumbnails; the file page records the original and its license. No portrait is generated or assigned from a name alone.", "", "| Person | File page | Artist | License |", "| --- | --- | --- | --- |"]
    for person in people:
        if not person["image"]:
            continue
        name = person["name"].replace("|", "\\|")
        artist = (person["artist"] or "Not specified").replace("|", "\\|")
        license_name = (person["license"] or "Unknown").replace("|", "\\|")
        source = person["source_url"]
        license_url = person["license_url"]
        license_cell = f"[{license_name}]({license_url})" if license_url else license_name
        credits.append(f"| {name} | [Commons image]({source}) | {artist} | {license_cell} |")
    missing = ", ".join(person["name"] for person in people if not person["image"])
    credits.extend(["", "## No verified reusable photo in this collection", "", missing, ""])
    (OUT / "README.md").write_text("\n".join(credits), encoding="utf-8")
    print(f"Saved {sum(p['image'] is not None for p in people)}/{len(people)} portraits to {OUT}")


if __name__ == "__main__":
    main()
