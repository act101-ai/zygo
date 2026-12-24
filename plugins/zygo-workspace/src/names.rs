//! The word tables of a derived member name `<workspace>-<word>` (automatic enlistment design E§5.3).
//!
//! One workspace has one theme and one order of its words. Both come from the workspace id only, so they are the same
//! in each launch and on each host with that id. Each word is `[a-z]`, at most 10 characters, and is not twice in its
//! theme. A change of a table changes the names of later sessions only: a record keeps its name.

use sha2::{Digest, Sha256};

/// The themes: a label and its words, separated by white space.
pub const THEMES: [(&str, &str); 6] = [
    (
        "colors",
        "amber amethyst apricot aqua ash auburn azure beige bisque black blond blue blush bone brass brick bronze brown
         buff burgundy butter camel canary caramel carmine cedar celadon cerise cerulean champagne charcoal cherry
         chestnut chocolate cinnabar cinnamon citron claret cobalt cocoa coffee copper coral cornflower cream crimson
         cyan denim dove ebony ecru eggplant emerald fawn fern flax forest fuchsia ginger gold goldenrod grape graphite
         gray green gunmetal hazel heather honey indigo iris ivory jade jasmine jet khaki lapis lavender lemon lilac
         lime linen magenta mahogany maize mango maroon mauve melon mint mocha moss mulberry mustard navy ochre olive
         onyx opal orange orchid oyster papaya peach pear pearl periwinkle pewter pine pink pistachio platinum plum
         poppy powder puce pumpkin purple quartz raspberry raven red rose rosewood ruby russet rust saffron sage salmon
         sand sandstone sangria sapphire scarlet seafoam sepia shamrock sienna silver sky slate smoke snow steel straw
         sunflower tan tangerine taupe tawny teal thistle tomato topaz turquoise  umber vanilla verdigris
         vermilion violet viridian walnut wheat white wine wisteria yellow zaffre",
    ),
    (
        "animals",
        "aardvark addax alpaca anteater antelope armadillo axolotl baboon badger bat beagle bear beaver beetle bison
         bobcat bonobo buffalo bunny camel capybara caribou cat chameleon cheetah chimp chinchilla chipmunk civet
         cougar cow coyote crab cricket dingo dog dolphin donkey dormouse dragonfly dugong echidna eland elephant elk
         ermine fennec ferret firefly fox frog gazelle gecko gerbil gibbon giraffe gnu goat gopher gorilla grizzly
         guanaco hamster hare hedgehog hippo horse husky hyrax ibex iguana impala jackal jaguar jellyfish jerboa
         kangaroo kinkajou kitten koala kudu ladybug lamb lemming lemur leopard lion lizard llama lobster loris lynx
         mammoth manatee mandrill mantis marlin marmoset marmot marten meerkat mink mole mongoose moose mouse mule
         muskox narwhal newt numbat ocelot octopus okapi opossum orca oryx otter ox panda pangolin panther pika
         platypus pony porcupine possum puma puppy quokka quoll rabbit raccoon ram reindeer rhino salamander seahorse
         seal serval shark sheep shrew skunk sloth snail squid squirrel starfish stingray stoat tamarin tapir tiger
         toad tortoise turtle vicuna vole wallaby walrus warthog weasel whale wildcat wolf wolverine wombat yak zebra",
    ),
    (
        "foods",
        "almond anchovy apple apricot arugula avocado bagel baklava banana barley basil bean beet biscuit blini
         blueberry bread brie brioche broccoli brownie bun burrito butter cabbage cake calzone candy cannoli caramel
         carrot cashew celery cereal chard cheddar cherry chickpea chili chive chowder churro cider cilantro cinnamon
         clove cobbler coconut coffee compote cookie couscous cracker cranberry crepe crouton crumpet cucumber cupcake
         curry custard date dill donut dumpling eclair edamame eggplant falafel fennel feta fig flan focaccia fondue
         fritter fudge garlic gelato ginger gnocchi gouda granola grape gravy guava gumbo hazelnut honey hummus jam
         jelly kale kebab ketchup kimchi kiwi kumquat lasagna leek lemon lentil lettuce lime lychee macaron mango
         maple meringue melon millet mint miso mochi muffin mushroom mustard noodle nougat nutmeg oatmeal okra olive
         omelet onion orange oregano paella pancake papaya paprika parfait parsley parsnip pasta pastry peach peanut
         pear pecan pepper pesto pickle pie pilaf pineapple pistachio pita pizza plum polenta popcorn potato praline
         pretzel prune pudding pumpkin quiche quinoa radish raisin ramen ravioli relish rhubarb rice risotto rosemary
         saffron sage salad salsa sandwich scone sesame shallot sherbet sorbet souffle soup spinach sprout squash
         stew strudel sundae sushi syrup taco tahini tamale tangerine tapioca tart tempura thyme toast toffee tofu
         tomato tortilla truffle turnip vanilla waffle walnut wasabi wonton yam yogurt zucchini",
    ),
    (
        "birds",
        "albatross anhinga ani auk avocet barbet bittern blackbird bluebird bobolink bowerbird brambling budgie
         bulbul bullfinch bunting bustard buzzard canary caracara cardinal cassowary catbird chaffinch  chickadee
         chicken chough cockatiel cockatoo condor conure coot cormorant cotinga courser cowbird crake crane creeper
         crossbill crow cuckoo curassow curlew dipper dove dowitcher drake drongo duck dunlin dunnock eagle egret eider
         emu falcon fantail fieldfare finch firecrest flamingo flicker flycatcher francolin  fulmar gadwall
         gannet godwit goldcrest goldeneye goldfinch goose goshawk grackle grebe greenfinch grosbeak grouse guillemot
         guineafowl gull harrier hawfinch hawk hen heron hobby honeyeater hoopoe hornbill ibis jacamar jacana jackdaw
         jaeger jay junco kakapo kea kestrel killdeer kingbird kingfisher kinglet kite kittiwake kiwi knot kookaburra
         lapwing lark limpkin linnet longspur loon lorikeet lory lovebird lyrebird macaw magpie mallard manakin martin
         meadowlark merganser merlin  moorhen motmot murre myna nightjar noddy nutcracker nuthatch oriole
         osprey ostrich ovenbird owl oxpecker parakeet parrot partridge peafowl pelican penguin petrel phalarope
         pheasant phoebe pigeon pintail pipit pitta plover pochard potoo pratincole ptarmigan puffin quail quetzal rail
         raven redpoll redshank redstart rhea roadrunner robin roller rook rosella ruff sanderling sandpiper sapsucker
         scaup scoter seriema shearwater shelduck shrike siskin skimmer skua skylark smew snipe sparrow spoonbill
         starling stilt stint stonechat stork sunbird swallow swan swift tanager teal tern thrasher thrush tinamou
         towhee toucan tragopan  trogon trumpeter turaco turkey turnstone veery vireo vulture wagtail warbler
         waxbill waxwing weaver wheatear whimbrel whinchat wigeon willet woodpecker wren wryneck yellowlegs",
    ),
    (
        "trees",
        "abele acacia ackee agave alder allspice almond aloe apple apricot araucaria arbutus ash aspen avocado azalea
         balsa balsam bamboo banyan baobab basswood bay bayberry beech birch bluegum bodhi bonsai boxwood brazilwood
         breadfruit briar buckeye buckthorn butternut buttonwood cacao cajeput calabash camellia camphor candlenut carob
         cashew cassia catalpa cedar ceiba cherry chestnut chinquapin cinchona cinnamon citron citrus clove coconut
         coffee coolibah copal coralwood cork cornel cottonwood crabapple cypress damson date dogwood durian ebony elder
         elm eucalypt feijoa fig filbert fir frangipani gardenia ginkgo grapefruit greengage guava gum hackberry
         hawthorn hazel heath hemlock hibiscus hickory holly hornbeam ilex incense ironbark ironwood jacaranda
         jackfruit jarrah juniper kapok karri kauri kumquat laburnum lacebark larch laurel lemon lilac lime linden
         locust logwood longan loquat lychee macadamia magnolia mahogany mango mangrove manzanita maple medlar mesquite
         mimosa monkeypod mulberry mulga myrrh myrtle nectarine nutmeg oak oleander olive orange osier padauk palm
         palmetto papaya pawpaw peach pear pecan pepper persimmon pine pistachio plane plum poinciana pomelo poplar
         privet  quandong quince rambutan rattan redbud redwood rimu rosewood rowan sandalwood sapele sapling
         sassafras satinwood senna sequoia  shadbush silkwood sloe soapberry sorrel spindle spruce sumac
         sycamore tallow tamarack tamarind tangerine teak thuja titoki toon totara tulipwood tupelo viburnum walnut
         wattle wenge whitebeam willow wisteria yellowwood yew yucca zebrawood",
    ),
    (
        "nature",
        "alcove alpine aurora autumn basin bay beach bedrock bloom bluff boulder bramble breeze brine brook bud bush
         butte caldera canopy canyon cape cascade cave cavern chasm cinder cirrus cliff cloud clover coast comet copse
         coral cosmos cove crag crater creek crest crystal cumulus current cyclone dale dawn daybreak delta desert dew
         dingle drift drizzle dune dusk earth ebb echo eclipse eddy ember equinox estuary evening fell fen fern field
         fjord flame flint flood flurry fog foliage ford forest fossil frond frost gale galaxy gap garden geyser glacier
         glade glen gorge granite grass gravel grotto grove gulch gulf gully gust harbor haze headland heath highland
         hill hollow horizon iceberg inlet island islet isthmus jungle knoll lagoon lake lava leaf ledge lichen light
         loam loch marsh meadow mesa meteor mist monsoon moon moor morning moss mountain mud nebula nectar night oasis
         ocean orbit outcrop pampas  pasture peak pebble petal plain planet plateau polar pollen pond prairie
         puddle pulsar quarry quasar rain rainbow range rapids ravine reed reef ridge rill ripple river rock root sand
         savanna scree sea season seed shade shale shore shower sierra silt sky sleet slope snow soil solstice spark
         spring sprout spur star steppe stone storm strait stream summer summit sun sunbeam sunrise sunset surf swale
         swamp tarn thaw thicket thorn thunder tide timber torrent trail tundra twig twilight typhoon upland vale valley
         vapor vine volcano wadi water wave weald wetland wheat wind winter wold wood zenith zephyr",
    ),
];

/// The first 8 bytes of the SHA-256 of `text`, as a number.
fn pick(text: &str) -> u64 {
    let d = Sha256::digest(text.as_bytes());
    d.iter().take(8).fold(0, |n, b| (n << 8) | u64::from(*b))
}

/// The theme of the workspace `ws_id`: its label, and its words in the order of that workspace (by the SHA-256 of
/// `<ws_id>/<word>`).
pub fn words(ws_id: &str) -> (&'static str, Vec<&'static str>) {
    let (label, text) = THEMES[(pick(ws_id) % THEMES.len() as u64) as usize];
    let mut words: Vec<&'static str> = text.split_ascii_whitespace().collect();
    words.sort_by_cached_key(|w| Sha256::digest(format!("{ws_id}/{w}").as_bytes()));
    (label, words)
}
