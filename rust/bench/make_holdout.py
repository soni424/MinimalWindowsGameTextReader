"""Builds a second picture set for a fair comparison: other sentences, fonts and scenes than the set that was used while
improving recognition. Output goes to bench/data/holdout. Nothing may be tuned against it."""
import json, random
import make_dataset as base

LINES = [
    "There were nine of us when the winter began. Now there are three.",
    "You smell like smoke and seawater. Where have you been, exactly?",
    "The queen's letter arrived too late, as her letters always do.",
    "Put the blade down, Tessaly. Nobody else has to get hurt today.",
    "It took me 20 years to find this place, and you tripped over it by accident.",
    "Don't thank me yet. The bridge is still half a mile away.",
    "Somewhere below us, something enormous is breathing.",
    "I'd rather eat my own boots than sail with Harrow again.",
    "The lock has five rings and no keyhole. Any ideas?",
    "Why would a baker need 400 candles in the middle of summer?",
    "If anyone asks, you were never here, and neither was I.",
    "She left this for you: a compass that points to nothing at all.",
    "Wait... did that statue just move, or am I losing my mind?",
    "Our guide vanished somewhere near Port Ashlin. So did the money.",
    "\"Every map is a promise,\" he used to say. \"And most promises are broken.\"",
    "Close the hatch! Water's coming in faster than we can pump it out!",
    "My brother isn't a thief. He's just very good at finding things.",
    "The old road is quicker, but no horse will set foot on it after dark.",
    "You've got one arrow, two enemies and a very bad plan.",
    "They buried the engine in 1862 and hoped the world would forget.",
    "What happened to the lighthouse? It was right here yesterday.",
    "I'm not angry. I'm disappointed, which is far more expensive.",
    "Give the ferryman a coin, but whatever you do, never tell him your name.",
    "That's the seventh door today. How large can one cellar be?",
]
OTHER = {"segoeui": "LSANS", "calibri": "GIL_____", "verdana": "REFSAN", "tahoma": "leelawui", "pala": "BKANT", "georgiai": "CENSCBK", "constan": "GOUDOS", "gara": "BELL", "trebucbd": "GOTHICB", "arialbd": "FRADM",
         "verdanab": "CALIFB", "corbel": "ERASMD", "arial": "MAIAN", "segoeuib": "LSANSD", "trebuc": "candara", "candara": "TCM_____", "papyrus": "POORICH", "agencyr": "TCCM____", "gothic": "MAIAN", "rock": "CALIST", "framd": "FRABK",
         "comic": "LHANDW", "bahnschrift": "GILB____", "palai": "CALISTI", "constani": "GOUDOSI", "timesi": "BOOKOSI", "georgia": "CENTURY"}

if __name__ == "__main__":
    original = base.font
    base.font = lambda name, size: original(OTHER[name.lower().removesuffix(".ttf")] + ".ttf", size)
    base.LINES, base.NAMES = LINES, ["Tessaly", "Harrow", "Brother Amund", "Queen Isolde", "The Ferryman"]
    folder = base.OUT / "holdout" / "ocr"
    folder.mkdir(parents=True, exist_ok=True)
    items = []
    for c, category in enumerate(base.CATEGORIES):
        for i in range(6):
            image, lines = base.make(category, LINES[(c * 7 + i * 5) % len(LINES)], random.Random(900_000 + 1000 * c + i))
            name = f"{category}_{i}.png"
            image.save(folder / name)
            items.append({"file": name, "category": category, "text": "\n".join(lines)})
    (folder / "manifest.json").write_text(json.dumps(items, indent=1), encoding="utf-8")
    print(len(items), "pictures")
