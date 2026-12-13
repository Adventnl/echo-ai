CREATE TABLE devices (device_id TEXT, label TEXT, firmware_ver TEXT, approved INTEGER,
                      token TEXT, token_confirmed_at INTEGER, config TEXT, config_sections TEXT);
CREATE TABLE system_config (key TEXT, value TEXT);
CREATE TABLE device_logs (id INTEGER PRIMARY KEY, device_id TEXT, ts INTEGER,
                          level TEXT, source TEXT, message TEXT);
INSERT INTO devices VALUES ('fixture-dot', 'Test Dot', 'v2.20.0-ea.4', 1,
                            NULL, 1, '{"startupVolume":85}', '[]');
INSERT INTO system_config VALUES ('global_device_config',
    '{"startupVolume":50,"owwOnDevice":"on","owwModel":"hey_jarvis_v0.1","ledScene":"standard"}');
INSERT INTO device_logs VALUES (1, 'fixture-dot', 100, 'info', 'controller', 'Legacy connected');
