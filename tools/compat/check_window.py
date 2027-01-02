"""Press keys and move the mouse on a real X11 screen (Xvfb) and check what the window example of qwplatform heard.
Needs xvfb and xdotool: xvfb-run -a python3 check_window.py --window target/debug/examples/window"""
import argparse
import re
import subprocess
import time
from pathlib import Path

KEYS = {  # what X11 calls it: what Quake does
    'a': 'a', 'F5': 'f5', 'Return': 'enter', 'space': 'space', 'Tab': 'tab', 'Up': 'uparrow', 'Shift_L': 'shift',
    'Control_R': 'ctrl', 'Alt_L': 'alt', 'KP_Enter': 'kp_enter', 'KP_Add': 'kp_plus', 'Delete': 'del', 'Prior': 'pgup',
    'slash': '/', '1': '1', 'Caps_Lock': 'capslock'}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--window', type=Path, required=True)
    args = parser.parse_args()

    def xdo(*words):
        subprocess.run(['xdotool', *map(str, words)], check=True, stdout=subprocess.DEVNULL)

    game = subprocess.Popen([str(args.window.resolve()), '--seconds', '12', '--fps', '200'], stdout=subprocess.PIPE, text=True)
    try:
        found = subprocess.run(['xdotool', 'search', '--sync', '--onlyvisible', '--name', '^QWNext: window$'],
                               check=True, capture_output=True, text=True, timeout=10).stdout.split()[0]
        time.sleep(2)
        xdo('windowfocus', '--sync', found)
        for key in KEYS:
            xdo('key', key)
        xdo('mousemove', '--window', found, 100, 50)
        xdo('mousemove', '--window', found, 140, 70)
        for button in (1, 2, 3, 4, 5):  # left, middle, right, wheel up, wheel down
            xdo('click', button)
        xdo('windowsize', found, 640, 400)
        out = game.communicate(timeout=30)[0]
    finally:
        game.kill()
    print(out[-3000:])
    if game.returncode:
        raise SystemExit(f'the window ended with {game.returncode}')

    def need(what, text):
        if not re.search(text, out):
            raise SystemExit(f'not heard: {what}')

    for key, name in KEYS.items():
        for down in ('true', 'false'):
            need(f'{key} {down}', rf'Key {{ at: [1-9]\d*, down: {down}, repeat: false, name: "{re.escape(name)}"')
    need('the text of a key', r'Text\("a"\)')
    need('the mouse', r'moved: \[40\.0, 20\.0\], place: \[140\.0, 70\.0\]')
    for x11, quake in ((1, 1), (2, 3), (3, 2)):
        need(f'button {x11}', rf'down: true, button: {quake}, place: \[140')
    need('wheel up', r'Wheel { at: \d+, by: 1\.0')
    need('wheel down', r'Wheel { at: \d+, by: -1\.0')
    need('the new size', r'\(640, 400\)')
    frames = int(re.search(r'(\d+) of them counted', out)[1])
    asked = [int(n) for n in re.search(r'counted: (\d+) requests .*, (\d+) by the drawing', out).groups()]
    if frames < 100 or max(asked) > frames / 10:
        raise SystemExit(f'{asked} requests for memory in {frames} frames')
    print(f'window: {len(KEYS)} keys, mouse, buttons, wheel and size heard; {asked} requests for memory in {frames} frames')


if __name__ == '__main__':
    main()
