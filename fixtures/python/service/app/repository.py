from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from .models import Order


class OrderRepository:
    def add(self, order: Order) -> None:
        self._items().append(order)

    def _items(self) -> list:
        return []
