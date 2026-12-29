# Pictures of the apps

Each picture is a PNG at twice the size it is drawn at, named for the device it was taken on and what it shows: `ipad-issues.png`, `iphone-chat.png`. The name decides how wide the page draws it. Each is taken twice, by day and by night (`ipad-issues-night.png`), and a page shows the one that matches its own colours. The build stops for a picture that no page shows.

They are taken from the apps themselves, in the simulator, on an org of made-up people, and never drawn by hand (decision 0193). `website/pictures.sh` takes them all again, from the steps in `iphone.steps` and `ipad.steps`; its first lines say how to make the org. Run it before a release, look at what changed, and commit it.

The Mac's own windows are not pictured yet: the iPad, on its side, lays out as the Mac does.
