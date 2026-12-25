from app import OrderService
from app.repository import OrderRepository
from app.nowhere import nothing

if __name__ == "__main__":
    OrderService(OrderRepository()).create(3)
