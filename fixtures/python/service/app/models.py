"""Domain models."""


class Model:
    def save(self) -> None:
        persist(self)


class Order(Model):
    def __init__(self, total: int) -> None:
        self.total = total


def persist(model: "Model") -> None:
    print(model)
