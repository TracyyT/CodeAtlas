import importlib


def load() -> None:
    importlib.import_module("app.dynamic")
