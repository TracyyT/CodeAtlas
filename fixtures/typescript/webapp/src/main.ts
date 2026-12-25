import { registerDashboard } from "@/routes/dashboard";
import { registerAdmin } from "./routes/admin";
import express from "express";
import "./styles.css";

const app = express();

registerDashboard(app);
registerAdmin(app);

export async function loadReports(name: string) {
  const reports = await import("./reports/monthly");
  await import(`./reports/${name}`);
  return reports.buildReport();
}
