import re

import pytest
from fastapi.testclient import TestClient

from app import mt_api
from app.mt_engine import (
    DEFAULT_GLOSSARY_PATH,
    Glossary,
    Hop,
    MTEngine,
    auto_protected,
    detect_language,
    mask,
    reflow,
    placeholders_valid,
    repair_numbers,
    restore,
    route,
    split_sentences,
)


class FakeBackend:
    """Wraps each segment in a marker; optional hooks simulate model failures."""

    def __init__(self, *, missing=(), mangle=None):
        self.missing = set(missing)
        self.mangle = mangle
        self.calls = []

    def available(self, model):
        return model not in self.missing

    def translate(self, model, texts, tag, beam_size):
        self.calls.append((model, tag, beam_size, list(texts)))
        out = []
        for text in texts:
            if self.mangle:
                text = self.mangle(text, beam_size)
            out.append(f"[{model.upper()}{tag or ''}]{text}")
        return out


def engine(backend=None):
    return MTEngine(backend or FakeBackend(), Glossary.load(DEFAULT_GLOSSARY_PATH))


# -- masking ---------------------------------------------------------------

def test_mask_restore_round_trip_protects_names_and_every_number():
    text = "Anna Beispiel war vom 12.03. bis 18.03.2026 bei uns: Metformin 1000 mg 1-0-1, HbA1c 7,2 %."
    masked, values = mask(text, ["Anna Beispiel"])
    assert not re.search(r"\d", re.sub(r"XQ\d+", "", masked))
    assert "Anna" not in masked
    assert values == ["Anna Beispiel", "12.03", "18.03.2026", "1000", "1-0-1", "HbA1c", "7,2"]
    assert masked.endswith("XQ7 %.")
    assert restore(masked, values) == text


def test_restore_handles_double_digit_placeholders():
    values = [f"v{i}" for i in range(1, 13)]
    translated = " ".join(f"XQ{i}" for i in range(12, 0, -1))
    assert placeholders_valid(translated, 12)
    assert restore(translated, values) == " ".join(f"v{i}" for i in range(12, 0, -1))


def test_placeholder_validation_rejects_missing_duplicate_and_foreign():
    assert not placeholders_valid("XQ1 XQ3", 3)
    assert not placeholders_valid("XQ1 XQ1 XQ2", 2)
    assert not placeholders_valid("XQ1 XQ2 XQ9", 2)
    assert placeholders_valid("kein Platzhalter", 0)


def test_source_text_that_looks_like_a_placeholder_is_itself_masked():
    masked, values = mask("Code XQ5 bleibt", [])
    assert values == ["XQ5"] and masked == "Code XQ1 bleibt"


def test_number_repair_restores_sequential_spellings_only_when_counts_match():
    assert repair_numbers("am 18.03.2026 um 8:30", "on 18.03.2016 at 8.30") == ("on 18.03.2026 at 8:30", True)
    assert repair_numbers("am 18.03.2026", "no date")[1] is False


# -- segmentation ------------------------------------------------------------

def test_sentence_split_handles_cyrillic_abbreviations_ordinals_and_protected_terms():
    parts = split_sentences("Прием 2 недели. Контроль через т.е. месяц. Затем УЗИ.")
    assert [p for p, _ in parts] == ["Прием 2 недели.", "Контроль через т.е. месяц.", "Затем УЗИ."]
    assert [p for p, _ in split_sentences("Termin am 12. März bei Dr. Muster. Danach Kontrolle.")] == [
        "Termin am 12. März bei Dr. Muster.", "Danach Kontrolle."]
    assert len(split_sentences("Klinik St. Anna Nord. Ende.", ["Klinik St. Anna Nord"])) == 2
    assert "".join(p + g for p, g in split_sentences("A b.  C d.")) == "A b.  C d."


def test_long_sentences_are_wrapped():
    text = " ".join(["Wort"] * 300) + "."
    parts = split_sentences(text)
    assert len(parts) > 1 and all(len(p) <= 400 for p, _ in parts)


def test_line_breaks_blank_lines_tabs_and_indentation_are_preserved():
    text = "Befund:\n\n  Erster Satz. Zweiter Satz.\r\nWert\t12\n\f---\n"
    result = engine().translate(text, "de", "ru", [])
    tag = "[DE-ZLE>>rus<<]"
    assert result.text == (
        f"{tag}Befund:\n\n  {tag}Erster Satz. {tag}Zweiter Satz.\r\n{tag}Wert\t12\n\f---\n"
    )
    assert result.characters == len(text) and result.warnings == 0


# -- engine fallback paths ------------------------------------------------------

def test_protected_names_and_numbers_come_back_verbatim():
    result = engine().translate("Anna Beispiel erhielt am 18.03.2026 Metformin 1000 mg 1-0-1.", "de", "uk", ["Anna Beispiel", " "])
    assert result.text == "[DE-ZLE>>ukr<<]Anna Beispiel erhielt am 18.03.2026 Metformin 1000 mg 1-0-1."


def test_dropped_placeholder_is_retried_with_wider_beam():
    backend = FakeBackend(mangle=lambda text, beam: text.replace("XQ2", "") if beam == 4 else text)
    result = engine(backend).translate("Kontrolle am 18.03.2026 mit 5 mg.", "de", "ru", [])
    assert [call[2] for call in backend.calls] == [4, 8]
    assert result.text.endswith("Kontrolle am 18.03.2026 mit 5 mg.") and result.warnings == 0


def test_persistent_placeholder_drop_falls_back_to_visible_numbers_with_repair():
    def mangle(text, beam):
        if "XQ" in text:
            return text.replace("XQ1", "")
        return text.replace("2026", "2016")

    backend = FakeBackend(mangle=mangle)
    result = engine(backend).translate("Kontrolle am 18.03.2026. Gut.", "de", "ru", [])
    assert result.text == "[DE-ZLE>>rus<<]Kontrolle am 18.03.2026. [DE-ZLE>>rus<<]Gut."
    assert result.warnings == 1
    # masked attempts at beam 4 and 8, then the failed segment with numbers visible
    assert backend.calls[-1][3] == ["Kontrolle am 18.03.2026."]


def test_segments_without_letters_are_not_sent_to_the_model():
    backend = FakeBackend()
    result = engine(backend).translate("18.03.2026\n1-0-1", "de", "ru", [])
    assert result.text == "18.03.2026\n1-0-1" and backend.calls == []


def test_ru_uk_pivots_through_english():
    assert route("ru", "uk") == [Hop("zle-en"), Hop("en-zle", ">>ukr<<")]
    assert route("de", "en") == [Hop("de-en")]
    assert route("uk", "de") == [Hop("zle-de")]
    backend = FakeBackend()
    result = engine(backend).translate("Контроль 2 недели.", "ru", "uk", [])
    assert result.text == "[EN-ZLE>>ukr<<][ZLE-EN]Контроль 2 недели."
    assert [c[0] for c in backend.calls] == ["zle-en", "en-zle"]


def test_pivot_checks_only_the_first_model_vocabulary():
    # The English pivot model cannot encode Cyrillic; checking the source
    # text against it masked every letter and returned the text unchanged.
    class Latin(FakeBackend):
        def unencodable(self, model, chars):
            if model.startswith("en-"):
                return {char for char in chars if "а" <= char.lower() <= "я" or char in "іїєґ"}
            return set()

    backend = Latin()
    result = engine(backend).translate("Жовчевий міхур не побільшений.", "uk", "ru", [])
    assert backend.calls[0][3] == ["Жовчевий міхур не побільшений."]
    assert result.text == "[EN-ZLE>>rus<<][ZLE-EN]Жовчевий міхур не побільшений."


# -- language detection -------------------------------------------------------

@pytest.mark.parametrize(("text", "language"), [
    ("Пациентка жалуется на боли.", "ru"),
    ("Пацієнтка скаржиться на біль.", "uk"),
    ("Der Patient wurde mit Verdacht auf Pneumonie aufgenommen.", "de"),
    ("The patient was admitted with suspected pneumonia.", "en"),
    ("Metformin 1000 mg", "de"),
    ("Frau Anna Beispiel erhält Metformin ab 18.03.2026.\n\nV.a. Pneumonie.", "de"),
    ("Status post appendectomy, no fever at discharge.", "en"),
])
def test_language_detection(text, language):
    assert detect_language(text) == language


# -- glossary -------------------------------------------------------------------

def test_german_abbreviations_are_expanded_case_sensitively_outside_names():
    backend = FakeBackend()
    result = engine(backend).translate(
        "V.a. Cholezystolithiasis, Z.n. OP, geb. 04.07.1961, v.a. nachts. V.a. Klinik", "de", "ru", ["V.a. Klinik"])
    assert backend.calls[0][3] == [
        "Verdacht auf Cholezystolithiasis, Zustand nach OP, geboren am XQ1, v.a. nachts."]
    assert result.text.endswith("geboren am 04.07.1961, v.a. nachts. V.a. Klinik")


def test_final_abbreviation_keeps_the_sentence_period():
    glossary = Glossary.load(DEFAULT_GLOSSARY_PATH)
    assert glossary.expand("Kontrolle ggf.", "de") == "Kontrolle gegebenenfalls."
    assert glossary.expand("ggf. Kontrolle", "de") == "gegebenenfalls Kontrolle"


def test_glossary_terms_are_masked_and_rendered_for_the_target_language():
    backend = FakeBackend()
    result = engine(backend).translate(
        "Die MRT zeigte eine 2,3 cm große Raumforderung. Die Milz war o.B.\nWiedervorstellung am 18.03.2027.",
        "de", "ru", [])
    assert backend.calls[0][3] == [
        "Die MRT zeigte eine XQ1 cm große XQ2.", "Die Milz war XQ1.", "XQ1 am XQ2."]
    tag = "[DE-ZLE>>rus<<]"
    assert result.text == (
        f"{tag}Die MRT zeigte eine 2,3 cm große объёмное образование. {tag}Die Milz war без особенностей.\n"
        f"{tag}повторный приём am 18.03.2027."
    )
    # A segment that is only a glossary term is not sent to the model.
    assert engine(FakeBackend()).translate("o.B.", "de", "en", []).text == "unremarkable."


def test_sentence_starting_with_a_rendered_term_is_capitalized():
    class Plain(FakeBackend):
        def translate(self, model, texts, tag, beam_size):
            return list(texts)

    result = engine(Plain()).translate("Wiedervorstellung am 18.03.2027.", "de", "uk", [])
    assert result.text == "Повторний прийом am 18.03.2027."


def test_fallback_keeps_names_masked_while_numbers_are_visible():
    def mangle(text, beam):
        if "XQ2" in text:  # names + numbers masked: model drops a placeholder
            return text.replace("XQ2", "")
        return text.replace("Anna", "Анна").replace("2026", "2016")

    backend = FakeBackend(mangle=mangle)
    result = engine(backend).translate("Anna Beispiel kam am 18.03.2026.", "de", "ru", ["Anna Beispiel"])
    assert backend.calls[-1][3] == ["XQ1 kam am 18.03.2026."]
    assert result.text == "[DE-ZLE>>rus<<]Anna Beispiel kam am 18.03.2026." and result.warnings == 1


def test_number_repair_never_swaps_reordered_numbers():
    assert repair_numbers("am 18.03.2026 in Haus 5", "in Haus 5 am 18.03.2016") == ("in Haus 5 am 18.03.2016", False)
    assert repair_numbers("XQ1 am 2026", "XQ1 at 2016") == ("XQ1 at 2026", True)


def test_abbreviations_only_expand_for_german_source():
    assert Glossary.load(DEFAULT_GLOSSARY_PATH).expand("V.a. test", "en") == "V.a. test"


def test_known_mistranslations_are_repaired_with_case_forms():
    glossary = Glossary.load(DEFAULT_GLOSSARY_PATH)
    source = "Raumforderung in der Leber."
    assert glossary.repair(source, "Пространственная нагрузка в печени.", "ru") == "Объёмное образование в печени."
    assert glossary.repair(source, "признаки пространственной нагрузки", "ru") == "признаки объёмного образования"
    assert glossary.repair(source, "з вимогою простору", "uk") == "з об'ємним утворенням"
    assert glossary.repair(source, "вимога простору 2 см", "uk") == "об'ємне утворення 2 см"
    assert glossary.repair(source, "показала пространственное требование", "ru") == "показала объёмное образование"
    assert glossary.repair("Zustand nach OP", "Condition after surgery", "en") == "Status post surgery"
    # Without the source term the target text is left alone.
    assert glossary.repair("Belastung", "пространственная нагрузка", "ru") == "пространственная нагрузка"


# -- API ------------------------------------------------------------------------

@pytest.fixture
def client():
    backend = FakeBackend(missing={"de-en"})
    mt_api.app.dependency_overrides[mt_api.get_engine] = lambda: engine(backend)
    yield TestClient(mt_api.app)
    mt_api.app.dependency_overrides.clear()


def test_health_does_not_load_models():
    assert TestClient(mt_api.app).get("/health").json() == {"status": "ok"}


def test_translate_endpoint_success_and_detection(client):
    response = client.post("/v1/translate", json={
        "text": "Пациентка Анна жалуется.", "source_language": None,
        "target_language": "de", "protected": ["Анна"],
    })
    assert response.status_code == 200
    assert response.json() == {
        "text": "[ZLE-DE]Пациентка Анна жалуется.", "detected_source_language": "ru",
        "characters": 24, "warnings": 0,
    }


@pytest.mark.parametrize(("body", "status", "code"), [
    ({"text": "Hallo Welt", "source_language": "fr", "target_language": "de"}, 422, "unsupported_language"),
    ({"text": "Hallo Welt", "source_language": "de", "target_language": "pl"}, 422, "unsupported_language"),
    ({"text": "Hallo Welt", "source_language": "de", "target_language": "de"}, 422, "same_language"),
    ({"text": "Der Patient ist stabil.", "source_language": None, "target_language": "de"}, 422, "same_language"),
    ({"text": "  \n ", "source_language": "de", "target_language": "ru"}, 422, "empty_text"),
    ({"text": "a" * 100_001, "source_language": "de", "target_language": "ru"}, 422, "too_large"),
    ({"text": "Hallo Welt", "source_language": "de", "target_language": "en"}, 503, "model_unavailable"),
])
def test_translate_endpoint_errors(client, body, status, code):
    response = client.post("/v1/translate", json=body)
    assert response.status_code == status
    assert response.json() == {"detail": {"code": code}}


def test_translate_endpoint_hides_unexpected_error_text(client):
    class Boom(FakeBackend):
        def translate(self, *args):
            raise RuntimeError("Anna Beispiel secret")

    mt_api.app.dependency_overrides[mt_api.get_engine] = lambda: engine(Boom())
    response = client.post("/v1/translate", json={"text": "Hallo Welt", "source_language": "de", "target_language": "ru"})
    assert response.status_code == 500
    assert "Anna" not in response.text


# -- PDF reflow, symbols, names, headings --------------------------------------

LETTER = (
    "Sehr geehrter Herr Dr. Hausmann,\n"
    "im Folgenden berichten wir über unsere gemeinsame Patientin\n"
    "Frau Anna Muster, die sich vom 01.03.2017 bis zum 05.03.2017 bei uns befand.\n"
    "Diagnosen\n"
    "• Ambulant erworbene Pneumonie (J15.9)\n"
    "• Arterielle Hypertonie\n"
    "Aktuelle Anamnese\n"
    "Frau Muster stellte sich mit Fieber und Dyspnoe in unserer\n"
    "Notfallambulanz vor. Kein Hinweis auf ein fokal-\n"
    "neurologisches Defizit.\n"
    "\n"
    "Blutkultur vom 01.03.2017: Befund ausstehend (wird im endgültigen Arztbrief nachgereicht)\n"
    "Röntgen-Thorax vom 01.03.2017: Infiltrat rechts.\n"
    "Ramipril 5 mg (z.B. Delix)  1-0-0\n"
    "Metformin 850 mg  1-0-1"
)


def test_reflow_joins_wrapped_sentences_and_keeps_blocks():
    glossary = Glossary.load(DEFAULT_GLOSSARY_PATH)
    assert reflow(LETTER, "de", lambda line: glossary.is_heading(line, "de")).split("\n") == [
        "Sehr geehrter Herr Dr. Hausmann,",
        "im Folgenden berichten wir über unsere gemeinsame Patientin Frau Anna Muster, "
        "die sich vom 01.03.2017 bis zum 05.03.2017 bei uns befand.",
        "Diagnosen",
        "• Ambulant erworbene Pneumonie (J15.9)",
        "• Arterielle Hypertonie",
        "Aktuelle Anamnese",
        "Frau Muster stellte sich mit Fieber und Dyspnoe in unserer Notfallambulanz vor. "
        "Kein Hinweis auf ein fokal-neurologisches Defizit.",
        "",
        "Blutkultur vom 01.03.2017: Befund ausstehend (wird im endgültigen Arztbrief nachgereicht)",
        "Röntgen-Thorax vom 01.03.2017: Infiltrat rechts.",
        "Ramipril 5 mg (z.B. Delix)  1-0-0",
        "Metformin 850 mg  1-0-1",
    ]


def test_reflow_collapses_double_spaces_only_inside_sentences():
    text = "Eine Episode, die von Ihnen  mit Antibiotika behandelt wurde.\nRamipril 5 mg  1-0-0"
    assert reflow(text, "de") == "Eine Episode, die von Ihnen mit Antibiotika behandelt wurde.\nRamipril 5 mg  1-0-0"


def test_short_lines_and_lowercase_continuations_in_russian():
    assert reflow("Жалобы\nна боль в груди.\nДиагноз", "ru") == "Жалобы на боль в груди.\nДиагноз"


def test_headings_bullets_and_table_columns_are_not_sent_to_the_model():
    backend = FakeBackend()
    result = engine(backend).translate("Nebendiagnosen:\n• Arterielle Hypertonie Grad 1\nRamipril 5 mg  1-0-0", "de", "ru", [])
    assert backend.calls[0][3] == ["Arterielle Hypertonie XQ1", "Ramipril XQ1 mg"]
    tag = "[DE-ZLE>>rus<<]"
    assert result.text == (
        f"Сопутствующие диагнозы:\n• {tag}Arterielle Hypertonie 1 степени\n{tag}Ramipril 5 mg  1-0-0"
    )


def test_names_after_titles_streets_and_postcodes_are_protected():
    text = ("Sehr geehrte Frau Kollegin, sehr geehrter Herr Dr. Hausmann,\n"
            "Frau Anna Muster, wohnhaft Lindenstraße 2, 50937 Köln. Frau M. lebt allein.\n"
            "Prof. Dr. B. Oss  Dr. W. Alles\nChefärztin")
    assert auto_protected(text, "de") == [
        "50937 Köln", "Anna Muster", "B. Oss", "Hausmann", "Lindenstraße 2", "M.", "W. Alles"]
    backend = FakeBackend()
    result = engine(backend).translate("Frau Muster lebt in der Lindenstraße 2 bei Frau Anna Muster.", "de", "uk", [])
    assert backend.calls[0][3] == ["XQ1 lebt in der XQ2 bei Frau XQ3."]
    assert result.text == "[DE-ZLE>>ukr<<]пані Muster lebt in der Lindenstraße 2 bei Frau Anna Muster."


def test_unencodable_symbols_are_masked_and_bullets_kept_literal():
    class Symbols(FakeBackend):
        def unencodable(self, model, chars):
            return chars & {"°", "μ", "®", "•"}

    backend = Symbols()
    result = engine(backend).translate("• Fieber bis 38,7°C, Leukozyten 16.000/μL, Delix® 1-0-0.", "de", "ru", [])
    assert backend.calls[0][3] == ["Fieber bis XQ1, Leukozyten XQ2, XQ3 XQ4."]
    assert result.text == "• [DE-ZLE>>rus<<]Fieber bis 38,7°C, Leukozyten 16.000/μL, Delix® 1-0-0."


def test_unknown_marker_is_never_emitted():
    backend = FakeBackend(mangle=lambda text, beam: text + " ⁇")
    result = engine(backend).translate("Die Patientin ist stabil.", "de", "ru", [])
    assert "⁇" not in result.text
    assert result.text == "Die Patientin ist stabil." and result.warnings == 1


def test_fully_unmasked_fallback_never_returns_a_translated_name():
    def mangle(text, beam):
        return text.replace("XQ1", "") if "XQ1" in text else text.replace("Muster", "Шаблон")

    result = engine(FakeBackend(mangle=mangle)).translate("Wir sahen Herrn Dr. Muster.", "de", "ru", [])
    assert result.text == "Wir sahen Herrn Dr. Muster." and result.warnings == 1


def test_rendered_label_keeps_the_rest_of_the_sentence_lowercase():
    backend = FakeBackend()
    result = engine(backend).translate("Pulmo: rechtsseitig feuchte Rasselgeräusche. Pulmo: Giemen beidseits.", "de", "ru", [])
    assert backend.calls[0][3] == ["Giemen beidseits."]
    assert result.text == "Лёгкие: справа влажные хрипы. Лёгкие: [DE-ZLE>>rus<<]Giemen beidseits."


@pytest.mark.parametrize(("source", "translated", "language", "expected"), [
    ("Patientin Frau Anna Muster", "пациентке, женщине Anna Muster", "ru", "пациентке, г-же Anna Muster"),
    ("Frau Anna Muster", "пацієнтку, жінку Anna Muster", "uk", "пацієнтку, пані Anna Muster"),
    ("seit dem Tag vor der Aufnahme", "со дня приема", "ru", "со дня поступления"),
    ("Röntgenaufnahme", "со дня приема", "ru", "со дня приема"),
    ("geboren am 01.01.1930", "родившейся в 01.01.1930", "ru", "родившейся 01.01.1930"),
    ("geboren am 01.01.1930", "яка народилася в 01.01.1930", "uk", "яка народилася 01.01.1930"),
])
def test_documented_target_repairs(source, translated, language, expected):
    assert Glossary.load(DEFAULT_GLOSSARY_PATH).repair(source, translated, language) == expected


def test_german_rewrites_and_phrase_terms():
    backend = FakeBackend()
    engine(backend).translate(
        "Sie fühle sich stark abgeschlagen. Appetit seit dem Tag vor der Aufnahme vermindert. "
        "Stuhlgang unauffällig. Kein Pflegegrad.", "de", "ru", [])
    assert backend.calls[0][3] == ["Sie fühle sich sehr schwach.", "Appetit XQ1 vermindert.", "Stuhlgang XQ1."]
    result = engine(FakeBackend()).translate("• Ambulant erworbene Pneumonie (J15.9)\nKein Pflegegrad.", "de", "ru", [])
    assert result.text == "• Внебольничная пневмония (J15.9)\nСтепень ухода (Pflegegrad) не установлена."


# -- CTranslate2 decode guard ----------------------------------------------

from app.mt_engine import CTranslate2Backend, DecodeGuard  # noqa: E402


def test_decode_guard_defaults_and_length_cap():
    guard = DecodeGuard()
    assert guard.max_decoding_length(10) == 25
    assert guard.max_decoding_length(1000) == 512
    # n-gram blocking is off on the first decode (it corrupts "mmol/l" lists and dosing schemes)
    assert guard.options([["a"] * 4, ["b"] * 20]) == {
        "disable_unk": True, "no_repeat_ngram_size": 0, "max_decoding_length": 40,
    }
    assert guard.options([["a"] * 4], block_repeats=True)["no_repeat_ngram_size"] == 3
    assert DecodeGuard(repeat_mode="always").options([["a"]])["no_repeat_ngram_size"] == 3
    assert DecodeGuard(repeat_mode="off").options([["a"]], block_repeats=True)["no_repeat_ngram_size"] == 0


def test_decode_guard_detects_runaway_output():
    guard = DecodeGuard()
    sentence = "▁Na ▁140 ▁mmol / l , ▁K ▁4 ▁mmol / l , ▁Cl ▁102 ▁mmol / l .".split()
    assert not guard.runaway(sentence, 100)
    assert not guard.runaway("▁1 - 0 - 0".split(), 100)
    assert guard.runaway("▁a ▁b , ▁x , ▁x , ▁x , ▁x ,".split(), 100)
    assert guard.runaway(["▁x"] * 4, 100)
    assert guard.runaway(["▁a", "▁b"], 2)


def test_decode_guard_reads_environment(monkeypatch):
    monkeypatch.setenv("MT_DISABLE_UNK", "0")
    monkeypatch.setenv("MT_NO_REPEAT_NGRAM", "4")
    monkeypatch.setenv("MT_NO_REPEAT_MODE", "always")
    monkeypatch.setenv("MT_MAX_LENGTH_RATIO", "2")
    monkeypatch.setenv("MT_MAX_LENGTH_EXTRA", "5")
    monkeypatch.setenv("MT_MAX_DECODING_LENGTH", "30")
    guard = DecodeGuard.from_env()
    assert guard == DecodeGuard(False, 4, "always", 2.0, 5, 30)
    assert guard.max_decoding_length(20) == 30
    monkeypatch.setenv("MT_NO_REPEAT_NGRAM", "not-a-number")
    monkeypatch.setenv("MT_NO_REPEAT_MODE", "sometimes")
    assert DecodeGuard.from_env().no_repeat_ngram_size == 3
    assert DecodeGuard.from_env().repeat_mode == "loop"


class _Tokenizer:
    """Character-level stand-in for a SentencePiece processor."""

    def __init__(self, unknown=()):
        self.unknown = set(unknown)

    def unk_id(self):
        return 0

    def encode(self, text, out_type=int):
        if out_type is str:
            return list(text)
        return [0 if char in self.unknown else ord(char) for char in text]

    def piece_to_id(self, piece):
        return 0 if piece in self.unknown else 1

    def decode(self, pieces):
        return "".join(piece if isinstance(piece, str) else chr(piece) for piece in pieces)


class _Result:
    def __init__(self, tokens):
        self.hypotheses = [tokens]


class _Translator:
    def __init__(self):
        self.calls = []

    def translate_batch(self, batch, **options):
        self.calls.append((batch, options))
        results = []
        for tokens in batch:
            tokens = [token for token in tokens if token != "</s>"]
            if tokens[:4] == list("loop") and not options["no_repeat_ngram_size"]:
                tokens = tokens + ["x"] * 6  # runaway repetition
            results.append(_Result(tokens))
        return results


def test_translate_passes_guard_options_and_keeps_order(tmp_path):
    import threading

    backend = CTranslate2Backend(tmp_path, guard=DecodeGuard())
    translator = _Translator()
    backend._get = lambda model: (translator, _Tokenizer(), _Tokenizer(), threading.Lock())
    texts = ["long sentence here"] + [f"s{i}" for i in range(16)]
    out = backend.translate("de-zle", texts, None, 4)
    assert out == texts
    assert len(translator.calls) == 2
    short_batch, short_options = translator.calls[0]
    long_batch, long_options = translator.calls[1]
    assert short_options["disable_unk"] is True and short_options["no_repeat_ngram_size"] == 0
    assert short_options["max_decoding_length"] < long_options["max_decoding_length"]
    assert long_options["max_decoding_length"] == int(1.5 * max(len(tokens) for tokens in long_batch)) + 10


def test_only_runaway_outputs_are_redecoded_with_ngram_blocking(tmp_path):
    import threading

    backend = CTranslate2Backend(tmp_path, guard=DecodeGuard())
    translator = _Translator()
    backend._get = lambda model: (translator, _Tokenizer(), _Tokenizer(), threading.Lock())
    out = backend.translate("zle-de", ["fine", "loop me"], None, 4)
    assert out == ["fine", "loop me"]
    assert len(translator.calls) == 2
    retried_batch, retried_options = translator.calls[1]
    assert retried_options["no_repeat_ngram_size"] == 3
    assert ["".join(tokens[:-1]) for tokens in retried_batch] == ["loop me"]


def test_symbols_missing_from_model_vocabulary_are_unencodable(tmp_path):
    import json

    model = tmp_path / "de-zle"
    model.mkdir()
    (model / "shared_vocabulary.json").write_text(json.dumps(list("abc,.1") + ["\u2581"]), encoding="utf-8")
    backend = CTranslate2Backend(tmp_path, guard=DecodeGuard())
    backend._tokenizers = lambda name: (_Tokenizer(unknown={"®"}), _Tokenizer())
    # "°" encodes without unk but is not in the model vocabulary; "ґ" is a
    # letter and must not be masked; "®" is unknown to SentencePiece itself.
    assert backend.unencodable("de-zle", {"°", "ґ", "®", ",", "a", "1"}) == {"°", "®"}


# -- per-language model routing (MT_MODEL_ROUTES / MT_EXTRA_MODEL_DIR) -------

from app.mt_engine import parse_model_routes  # noqa: E402


def test_model_routes_parse_valid_entries_and_skip_invalid_ones():
    routes = parse_model_routes(
        " de>uk:de-zle-opus_ft_clean_0_3, uk>de:zle-de-opus_ft_clean_0_3 ,ru>de:zle-de-opus_ft_clean_0_3,"
        "ru>uk:pivot-model,de>de:x,xx>de:y,de>ru:../escape,de>en:,garbage"
    )
    assert routes == {
        ("de", "uk"): "de-zle-opus_ft_clean_0_3",
        ("uk", "de"): "zle-de-opus_ft_clean_0_3",
        ("ru", "de"): "zle-de-opus_ft_clean_0_3",
    }
    assert parse_model_routes(None) == {} and parse_model_routes("") == {}


def test_without_routes_every_pair_uses_the_baseline_model(monkeypatch):
    monkeypatch.delenv("MT_MODEL_ROUTES", raising=False)
    eng = engine()
    assert eng.routes == {}
    for source, target in (("de", "uk"), ("de", "ru"), ("uk", "de"), ("ru", "de"), ("ru", "uk")):
        assert eng.hops(source, target) == route(source, target)


def test_routes_from_environment_override_only_the_configured_pairs(monkeypatch):
    monkeypatch.setenv("MT_MODEL_ROUTES", "de>uk:de-zle-ft,uk>de:zle-de-ft,ru>de:zle-de-ft")
    backend = FakeBackend()
    eng = engine(backend)
    assert eng.hops("de", "uk") == [Hop("de-zle-ft", ">>ukr<<")]
    assert eng.hops("de", "ru") == [Hop("de-zle", ">>rus<<")]
    assert eng.hops("uk", "de") == [Hop("zle-de-ft")]
    assert eng.hops("ru", "de") == [Hop("zle-de-ft")]
    eng.translate("Guten Tag.", "de", "uk")
    eng.translate("Guten Tag.", "de", "ru")
    assert [call[:2] for call in backend.calls] == [("de-zle-ft", ">>ukr<<"), ("de-zle", ">>rus<<")]


def test_missing_routed_model_falls_back_to_baseline_with_one_warning(caplog):
    backend = FakeBackend(missing={"de-zle-ft"})
    eng = MTEngine(backend, Glossary.load(DEFAULT_GLOSSARY_PATH), routes={("de", "uk"): "de-zle-ft"})
    with caplog.at_level("WARNING", logger="app.mt_engine"):
        eng.translate("Guten Tag.", "de", "uk")
        eng.translate("Guten Abend.", "de", "uk")
    assert {call[0] for call in backend.calls} == {"de-zle"}
    warnings = [r for r in caplog.records if "unavailable" in r.getMessage()]
    assert len(warnings) == 1 and "de-zle-ft" in warnings[0].getMessage()
    assert "Guten" not in caplog.text  # never log medical text


def _model_dir(root, name):
    directory = root / name
    directory.mkdir(parents=True)
    for file in ("model.bin", "source.spm", "target.spm"):
        (directory / file).write_bytes(b"x")
    return directory


def test_extra_model_dir_serves_only_names_missing_from_the_main_dir(tmp_path):
    main, extra = tmp_path / "main", tmp_path / "extra"
    _model_dir(main, "de-zle")
    _model_dir(extra, "de-zle")  # must never shadow the baseline
    ft = _model_dir(extra, "de-zle-ft")
    backend = CTranslate2Backend(main, extra_model_dir=extra, guard=DecodeGuard())
    assert backend.directory("de-zle") == main / "de-zle"
    assert backend.directory("de-zle-ft") == ft and backend.available("de-zle-ft")
    assert not backend.available("zle-de-ft")
    assert not CTranslate2Backend(main, guard=DecodeGuard()).available("de-zle-ft")


def test_extra_model_dir_from_environment(tmp_path, monkeypatch):
    monkeypatch.setenv("MT_EXTRA_MODEL_DIR", str(tmp_path / "extra"))
    ft = _model_dir(tmp_path / "extra", "zle-de-ft")
    backend = CTranslate2Backend(tmp_path / "main", guard=DecodeGuard())
    assert backend.directory("zle-de-ft") == ft
    monkeypatch.delenv("MT_EXTRA_MODEL_DIR")
    assert CTranslate2Backend(tmp_path / "main", guard=DecodeGuard()).extra_model_dir is None


def test_cooperative_deadline_raises_translation_timeout():
    import time
    from app.mt_engine import TranslationTimeout

    with pytest.raises(TranslationTimeout):
        engine().translate("Guten Tag.", "de", "uk", deadline=time.monotonic() - 1.0)


def test_segment_count_limit_rejects_pathological_fragmented_input(monkeypatch):
    import app.mt_engine as mt_mod
    from app.mt_engine import TooLarge

    monkeypatch.setattr(mt_mod, "MAX_SEGMENTS", 3)
    text = "\n".join(f"Satz nummer {i} mit Befund." for i in range(6))
    with pytest.raises(TooLarge):
        engine().translate(text, "de", "uk")


def test_control_characters_stripped_while_preserving_layout():
    result = engine().translate("Hallo\x00Welt\x07\nZeile\t2.", "de", "uk")
    assert "\x00" not in result.text
    assert "\x07" not in result.text
    assert "\n" in result.text and "\t" in result.text


def test_model_directory_blocks_traversal_and_symlink_escape(tmp_path):
    import os
    from app.mt_engine import ModelUnavailable

    main = tmp_path / "main"
    main.mkdir()
    outside = _model_dir(tmp_path / "outside", "escaped")
    backend = CTranslate2Backend(main, guard=DecodeGuard())

    assert not backend.available("../outside/escaped")
    with pytest.raises(ModelUnavailable):
        backend.directory("../outside/escaped")

    link = main / "sym-model"
    try:
        os.symlink(outside, link)
    except (OSError, NotImplementedError):
        pytest.skip("symlinks unavailable in current environment")

    assert not backend.available("sym-model")
    with pytest.raises(ModelUnavailable):
        backend.directory("sym-model")


# -- Spanish (es) & dynamic glossary overrides ---------------------------------

def test_spanish_routes_and_pivot_translation():
    assert route("de", "es") == [Hop("de-es")]
    assert route("es", "de") == [Hop("es-de")]
    assert route("en", "es") == [Hop("en-es")]
    assert route("es", "en") == [Hop("es-en")]
    assert route("ru", "es") == [Hop("zle-en"), Hop("en-es")]
    assert route("uk", "es") == [Hop("zle-en"), Hop("en-es")]
    assert route("es", "ru") == [Hop("es-en"), Hop("en-zle", ">>rus<<")]
    assert route("es", "uk") == [Hop("es-en"), Hop("en-zle", ">>ukr<<")]

    backend = FakeBackend()
    de_to_es = engine(backend).translate("Der Patient ist stabil.", "de", "es", [])
    assert de_to_es.text == "[DE-ES]Der Patient ist stabil."

    ru_to_es = engine(backend).translate("Пациент стабилен.", "ru", "es", [])
    assert ru_to_es.text == "[EN-ES][ZLE-EN]Пациент стабилен."

    es_to_uk = engine(backend).translate("El paciente está estable.", "es", "uk", [])
    assert es_to_uk.text == "[EN-ZLE>>ukr<<][ES-EN]El paciente está estable."


@pytest.mark.parametrize(("text", "language"), [
    ("El paciente presenta fiebre y tos desde ayer con tratamiento antibiótico.", "es"),
    ("Diagnóstico de neumonía adquirida en la comunidad. Control en consulta.", "es"),
    ("¿Tiene dolor en el pecho o falta de aire durante la noche?", "es"),
    ("Mit freundlichen Grüßen, Überprüfung der Hüfte für den Patienten.", "de"),
    ("Für die Kontrolle über vier Wochen mit täglicher Übung.", "de"),
])
def test_spanish_language_detection_without_german_regression(text, language):
    assert detect_language(text) == language


def test_static_glossary_spanish_headings_titles_and_terms():
    backend = FakeBackend()
    eng = engine(backend)
    assert eng.translate("o.B.", "de", "es", []).text == "sin hallazgos patológicos."
    assert backend.calls == []

    result = eng.translate(
        "Diagnosen:\nNebendiagnosen:\nFrau Muster zeigte eine Raumforderung.",
        "de",
        "es",
        [],
    )
    assert result.text.startswith("Diagnósticos:\nDiagnósticos secundarios:\n")
    assert "Sra. Muster" in result.text
    assert "lesión ocupante de espacio" in result.text


def test_dynamic_glossary_overrides_precedence_and_non_mutation():
    baseline = Glossary.load(DEFAULT_GLOSSARY_PATH)
    overrides = [
        {
            "entry_kind": "term",
            "source_language": "de",
            "target_language": "ru",
            "source_text": "Raumforderung",
            "target_text": "новообразование (клинический термин)",
            "case_sensitive": False,
        },
        {
            "entry_kind": "term",
            "source_language": "de",
            "target_language": "ru",
            "source_text": "Bronchitis",
            "target_text": "бронхит",
            "case_sensitive": False,
        },
        {
            "entry_kind": "term",
            "source_language": "de",
            "target_language": "ru",
            "source_text": "akute Bronchitis",
            "target_text": "острый бронхит (приоритет)",
            "case_sensitive": False,
        },
        {
            "entry_kind": "term",
            "source_language": "de",
            "target_language": "en",
            "source_text": "AST",
            "target_text": "aspartate aminotransferase",
            "case_sensitive": True,
        },
        {
            "entry_kind": "heading",
            "source_language": "de",
            "target_language": "es",
            "source_text": "Diagnosen",
            "target_text": "Diagnósticos principales",
            "case_sensitive": False,
        },
        {
            "entry_kind": "abbreviation",
            "source_language": "de",
            "target_language": None,
            "source_text": "KHK",
            "target_text": "Koronare Herzkrankheit",
            "case_sensitive": True,
        },
        {
            "entry_kind": "rewrite",
            "source_language": "de",
            "target_language": "es",
            "source_text": "stark reduziert",
            "target_text": "deutlich vermindert",
            "case_sensitive": False,
        },
    ]

    backend = FakeBackend()
    eng = MTEngine(backend, baseline)

    # Dynamic term overrides static mt_glossary.json and longest phrase wins.
    res_ru = eng.translate(
        "KHK und akute Bronchitis mit Raumforderung.",
        "de",
        "ru",
        [],
        glossary_entries=overrides,
    )
    assert "Koronare Herzkrankheit" in res_ru.text
    assert "острый бронхит (приоритет)" in res_ru.text
    assert "новообразование (клинический термин)" in res_ru.text
    assert "объёмное образование" not in res_ru.text

    # Case-sensitive term matches exact case only.
    res_en_match = eng.translate("Labor AST erhöht.", "de", "en", [], glossary_entries=overrides)
    res_en_lower = eng.translate("Labor ast erhöht.", "de", "en", [], glossary_entries=overrides)
    assert "aspartate aminotransferase" in res_en_match.text
    assert "aspartate aminotransferase" not in res_en_lower.text

    # Dynamic heading override and target-scoped rewrite apply for es only.
    res_es = eng.translate(
        "Diagnosen:\nAppetit stark reduziert.",
        "de",
        "es",
        [],
        glossary_entries=overrides,
    )
    assert res_es.text.startswith("Diagnósticos principales:\n")
    assert "deutlich vermindert" in res_es.text

    # Target-scoped rewrite ("es") must not fire for "ru" or target_language=None.
    overridden = baseline.with_overrides(overrides)
    assert overridden.expand("Appetit stark reduziert.", "de", "es") == "Appetit deutlich vermindert."
    assert overridden.expand("Appetit stark reduziert.", "de", "ru") == "Appetit stark reduziert."
    assert overridden.expand("Appetit stark reduziert.", "de") == "Appetit stark reduziert."

    # Baseline glossary on the shared engine must remain completely unmutated.
    assert baseline.heading("Diagnosen:", "de", "es") == "Diagnósticos:"
    res_baseline = eng.translate("Die MRT zeigte eine Raumforderung.", "de", "ru", [])
    assert "объёмное образование" in res_baseline.text
    assert "новообразование (клинический термин)" not in res_baseline.text


def test_dynamic_glossary_overrides_escape_regex_metacharacters():
    overrides = [
        {
            "entry_kind": "term",
            "source_language": "de",
            "target_language": "en",
            "source_text": "C+ (Grad 1)",
            "target_text": r"\1 Grade 1 \g<0>",
            "case_sensitive": True,
        },
        {
            "entry_kind": "term",
            "source_language": "de",
            "target_language": "en",
            "source_text": "(a+)+$",
            "target_text": "literal-regex-pattern",
            "case_sensitive": False,
        },
        {
            "entry_kind": "rewrite",
            "source_language": "de",
            "target_language": None,
            "source_text": "St.p. [OP]",
            "target_text": r"Zustand nach \1 Operation",
            "case_sensitive": False,
        },
    ]

    eng = engine()
    res = eng.translate(
        "St.p. [OP] mit Befund C+ (Grad 1) und Muster (a+)+$.",
        "de",
        "en",
        [],
        glossary_entries=overrides,
    )
    assert r"Zustand nach \1 Operation" in res.text
    assert r"\1 Grade 1 \g<0>" in res.text
    assert "literal-regex-pattern" in res.text

    # Evil ReDoS input must not match or hang when pattern is escaped literally.
    redos_res = eng.translate("Befund " + ("a" * 40) + "!", "de", "en", [], glossary_entries=overrides)
    assert "literal-regex-pattern" not in redos_res.text


def test_translategemma_and_hybrid_support_spanish_and_dynamic_overrides():
    from app.mt_llm import HybridMTEngine, TranslateGemmaEngine, build_translategemma_prompt

    prompt = build_translategemma_prompt("Patient stabil.", "de", "es")
    assert "German (de) to Spanish (es)" in prompt
    assert "Please translate the following German text into Spanish:" in prompt

    class StubClient:
        def __init__(self, available: bool = True):
            self._available = available
            self.prompts: list[str] = []

        def available(self) -> bool:
            return self._available

        def complete(self, prompt: str, *, max_tokens: int, deadline: float | None = None) -> str:
            self.prompts.append(prompt)
            body = prompt.split("\n\n\n", 1)[1].split("<end_of_turn>", 1)[0]
            return f"[TG]{body}"

    overrides = [
        {
            "entry_kind": "heading",
            "source_language": "de",
            "target_language": "es",
            "source_text": "Diagnosen",
            "target_text": "Diagnósticos clínicos",
            "case_sensitive": False,
        },
        {
            "entry_kind": "term",
            "source_language": "de",
            "target_language": "es",
            "source_text": "Kontrolltermin",
            "target_text": "cita de seguimiento",
            "case_sensitive": False,
        },
    ]

    baseline = Glossary.load(DEFAULT_GLOSSARY_PATH)
    llm_client = StubClient(available=True)
    llm = TranslateGemmaEngine(llm_client, baseline, parallel=1)
    hybrid = HybridMTEngine(engine(FakeBackend()), llm=llm, fallback_on_error=True)

    with_override = hybrid.translate(
        "Diagnosen:\nNächster Kontrolltermin in 2 Wochen.",
        "de",
        "es",
        [],
        glossary_entries=overrides,
    )
    assert with_override.text.startswith("Diagnósticos clínicos:\n")
    assert "cita de seguimiento" in with_override.text
    assert "Kontrolltermin" not in llm_client.prompts[-1]

    # Subsequent call without overrides must use the baseline glossary untouched.
    without_override = hybrid.translate("Diagnosen:\nNächster Kontrolltermin in 2 Wochen.", "de", "es", [])
    assert without_override.text.startswith("Diagnósticos:\n")
    assert "cita de seguimiento" not in without_override.text

    # When LLM is unavailable, HybridMTEngine falls back to Opus and still forwards glossary_entries.
    fallback_hybrid = HybridMTEngine(engine(FakeBackend()), llm=TranslateGemmaEngine(StubClient(False), baseline), fallback_on_error=True)
    fb_res = fallback_hybrid.translate(
        "Diagnosen:\nNächster Kontrolltermin in 2 Wochen.",
        "de",
        "es",
        [],
        glossary_entries=overrides,
    )
    assert fb_res.text.startswith("Diagnósticos clínicos:\n")
    assert "cita de seguimiento" in fb_res.text
