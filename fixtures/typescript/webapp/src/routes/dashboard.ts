import { authMiddleware } from "@/auth";
import { UserService } from "../services/user-service";

interface App {
  get(path: string, handler: (token: string) => unknown): void;
}

export const dashboardRoutes = {
  home(token: string) {
    authMiddleware(token, () => undefined);
    const service: UserService = new UserService("user:");
    return service.currentUser(token);
  },
};

export function registerDashboard(app: App): void {
  app.get("/", dashboardRoutes.home);
}
