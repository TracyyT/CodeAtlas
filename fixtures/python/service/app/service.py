from __future__ import annotations

import app.pricing
from . import models
from .models import Order
from .plugins import loader
from .repository import *


class OrderService:
    def __init__(self, repository: OrderRepository) -> None:
        self.repository = repository

    def create(self, amount: int) -> Order:
        order = Order(app.pricing.with_tax(amount))
        order.save()
        self.repository.add(order)
        loader.load()
        models.persist(order)
        return order
