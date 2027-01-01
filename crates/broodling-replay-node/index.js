const native = require('./prebuilds/x64.node')

// Small enough that a call takes a few hundredths of a second at most.
const FRAMES_PER_CALL = 100

// Plays on a little, and returns whether the replay has reached its end. This is a function of its
// own because V8 always notices that a worker is being terminated as it enters one, and in a loop
// only now and then.
function advance() {
  const ended = native.advance(FRAMES_PER_CALL)
  if (typeof ended === 'string') {
    throw new Error(ended)
  }
  return ended
}

exports.playReplay = function playReplay(data) {
  // The native module must never have to throw (see its lib.rs)
  if (!(data instanceof Uint8Array)) {
    throw new TypeError('data must be a Uint8Array')
  }
  const error = native.start(data)
  if (error !== undefined) {
    throw new Error(error)
  }
  while (!advance()) {}
  return JSON.parse(native.finish())
}
