const logger = require("./logger");
const { View } = require("./view.jsx");

function createServer(root) {
  logger.info(root);
  return new View(root);
}

module.exports = { createServer };
