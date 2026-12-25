exports.info = function (message) {
  write(message);
};

function write(message) {
  process.stdout.write(String(message));
}
