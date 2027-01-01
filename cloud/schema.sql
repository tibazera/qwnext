CREATE TABLE IF NOT EXISTS reports (
  n INTEGER PRIMARY KEY, day TEXT NOT NULL, id TEXT NOT NULL,  -- id: random, made by the client; no name, no address
  version TEXT, os TEXT, cpu TEXT, gpu TEXT, ram INTEGER, width INTEGER, height INTEGER, scale INTEGER,
  preset TEXT, map TEXT, cap INTEGER, vsync INTEGER, seconds INTEGER, fps INTEGER, low INTEGER
);
CREATE INDEX IF NOT EXISTS reports_id ON reports (id, day);
CREATE INDEX IF NOT EXISTS reports_day ON reports (day);
