/**
 * How the game had left a player when the replay ended: still playing (`undecided`), gone by
 * losing their connection (`dropped`), gone by leaving or being eliminated (`defeated`),
 * `victorious`, or in a `draw`.
 */
export type PlayerResult = 'undecided' | 'dropped' | 'defeated' | 'victorious' | 'draw'

/** One human or computer player of the game. */
export interface PlayerOutcome {
  /** The player's slot in the game, 0 to 7. */
  slot: number
  result: PlayerResult
}

/** What playing a replay to its end showed. */
export interface ReplayOutcome {
  /** The frames the replay holds. */
  frames: number
  /**
   * Whether the engine stayed exact to the end. When it did not, the results are those of a game
   * that may have gone differently from the real one.
   */
  exact: boolean
  /** The players the game started with, in slot order. */
  players: PlayerOutcome[]
}

/**
 * Plays a replay file to its end and reports how the game had left each player.
 *
 * A replay never holds its own recorder's departure. When the recorder was the one who quit, the
 * players still in the game at the last frame are `undecided`.
 *
 * This blocks for as long as the game takes to play, seconds for a long one, so run it on a worker
 * thread. Terminating the worker stops it within a fraction of a second. It throws if the file is
 * not a readable replay or holds a game the engine refuses to start.
 */
export function playReplay(data: Uint8Array): ReplayOutcome
