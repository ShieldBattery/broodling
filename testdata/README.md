# Test data

Tests load these files from this directory and never from outside the repository.

- `replays/` holds replay fixtures for the loader: broodrep's test fixtures, kept under their
  original names. The fuzz seeds are derived from them.
- `games/` holds whole games, which the engine plays to their end.

A replay carries its players' names and its map, so add one only if it may be published.
