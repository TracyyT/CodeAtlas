const { createServer } = require("./lib/server");
const logger = require("./lib/logger");
const path = require("path");

const server = createServer(path.join("a", "b"));
logger.info(server);
logger.missing();
