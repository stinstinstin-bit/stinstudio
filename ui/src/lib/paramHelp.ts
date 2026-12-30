// Which help text (i18n/help.ts) an effect's or instrument's control shows. The tables run to
// thousands of rows, most of them the same control repeated (32 drum lanes, 128 routes), so a
// control is found by a pattern of its row id. test/helpAudit.ts lists the rows no pattern covers.
import { t, type TranslationKey } from './i18n';
import type { en } from '../i18n/help';

type HelpKey<K = keyof typeof en> = K extends `h.${infer Name}` ? Name : never;
/** `pattern>text`, separated by spaces; the first pattern that matches the whole row id wins. */
const table = (s: string) => s.trim().split(/\s+/).map(x => {
  const at = x.lastIndexOf('>');
  return { re: new RegExp(`^(?:${x.slice(0, at)})$`), key: ('h.' + x.slice(at + 1)) as `h.${HelpKey}` };
});

const LFO = String.raw`shape>lfoshape rate>rate (sync|div)>lfodiv phase>lfophase`;
const pre = (p: string, s: string) => s.split(/\s+/).map(x => p + x).join(' ');
const FOLLOW = 'fol\\d.src>msrc fol\\d.att>att fol\\d.rel>rel fol\\d.gain>sens';
const ENV = 'env\\d.trig>trig env\\d.att>e.att env\\d.hold>e.hold env\\d.dec>e.dec env\\d.sus>e.sus env\\d.rel>e.rel env\\d.thr>thr';

const RULES: Record<string, ReturnType<typeof table>> = {
  // dynamics
  comp: table('thr>thr ratio>ratio att>att rel>rel gain>makeup det>detect'),
  fet: table('input>fetin output>out ratio>ratio attack>att release>rel mix>mix'),
  enhance: table('mode>enhmode amount>magnitude match>levelmatch'),
  limit: table('gain>lgain ceil>ceil rel>rel auto>autorel look>look link>link out>out'),
  gate: table('thr>gthr hyst>hyst ratio>gratio floor>gfloor att>att hold>hold rel>e.rel look>look mode>gmode schp>schp sclp>sclp det>detect listen>sclisten'),
  deess: table('thr>essthr range>essrange freq>essfreq mode>essmode look>look listen>esslisten detect>essdetect'),
  multiband: table('depth>depth time>mbtime up>up down>down in>in out>out x(lo|hi)>xover g[lmh]>bandlevel d[lmh]>thr u[lmh]>uthr'),
  pump: table('curve>pumpcurve len>pumplen mix>mix slope>pumpslope trig>trig thr>thr hold>hold split>bands xover>xover (lo|hi)>pumpband'),
  master: table('target>loudtarget drive>lgain ceil>ceil tone>tone (sub|low|mid|pres|air)>bandeq x(lo|hi)>xover t[lmh]>thr ratio>ratio w[lmh]>width clip>clipamt match>levelmatch g[lmh]>bandlevel gt>mbtime punch>punch'),
  grip: table(String.raw`topo>topo u.ghost>ulift note_len>hold thr>thr ratio>ratio att>att rel>rel model>model trig>trig makeup>makeup mix>mix mode>mode bands>bands in>in out>out knee>knee range>range
    hold>hold look>look auto_thr>autothr auto_rel>autorel (auto_gain|gain_freeze)>autogain link>link stereo>stereoWhere dry>dry wet>wet detect>detect char>charamt drive>drive
    char_pos>charpos drift>drift os>quality eco>eco sc_hp>schp sc_lp>sclp sc_bell_.>scbell sc_listen>sclisten beat_div>beatdiv beat_curve>beatcurve beat_offset>beatoffset beat_len>beatlen
    rel_beat>relbeat spark_all>sparkall sc_gain>sens u.thr>uthr u.(lift|ratio)>up u.att>att u.rel>rel u.floor>ufloor g.thr>gthr g.range>gfloor g.att>att g.hold>hold g.rel>e.rel
    g.char>model g.hyst>hyst g.ratio>gratio ds.thr>essthr ds.range>essrange ds.freq>essfreq ds.detect>essdetect ds.band>essmode ds.listen>esslisten ds.look>look
    t.attack>tattack t.sustain>tsustain t.speed>tspeed t.focus>focus t.guard>guard xo\d>xover slope>xslope phase>phase b\d.mode>bandmode b\d.thr>thr b\d.amt>depth b\d.gain>bandlevel
    b\d.solo>solo b\d.mute>mute b\d.place>stereoWhere b\d.src>trig legacy>legacy`),
  crest: table(String.raw`m.drop>dropaware gain>lgain ceiling>ceil style>model release>rel look>look target>loudtarget link(_rel)?>link dither>dither mode>mode attack>att auto>autorel lclip>clipamt
    lqual>quality dc>dc delta>delta match>levelmatch out>out nshape>dither platform>platform kscale>anview c.drive>drive c.ceiling>ceil c.shape>shape c.soft>knee c.bands>bands c.where>stereoWhere
    c.qual>quality c.out>out c.x\d>xover c.b\d.trim>drive c.b\d.shape>shape m.loud>lgain m.tone>tone m.glue>glue m.width>width m.punch>punch m.low>bandeq m.clip>clipamt m.gain>lgain m.style>model
    m.eq\d>bandeq m.x(lo|hi)>xover m.thr\d>thr m.ratio>ratio m.low_hz>xover m.low_ctl>glue m.clip_amt>clipamt m.clip_shape>shape m.clip_q>quality m.leveler>leveler m.style_t>loudtarget legacy>legacy`),
  // tone
  eq: table('out>out f>freq g>gain q>q'),
  carve: table(String.raw`b\d+_freq>freq b\d+_gain>gain b\d+_q>q b\d+_shape>bshape b\d+_move>bmove b\d+_place>stereoWhere character>charamt output>out mode>mode phase>phase lin_res>quality quality>quality
    trim>in depth>eqdepth auto_gain>autogain color>drive parallel>parallel solo>solo split_type>split split_freq>xover split_slope>xslope split_thr>thr split_speed>splitspeed listen>splitlisten
    bands_on>split match_amount>matchamt match_smooth>matchsmooth match_bands>matchsmooth match_learn>matchlearn match_source>matchsrc sketch_over>sketch b\d+_on>bon b\d+_slope>bslope b\d+_thr>thr
    b\d+_auto_thr>autothr b\d+_ratio>ratio b\d+_knee>knee b\d+_att>att b\d+_rel>rel b\d+_auto_rel>autorel b\d+_range>range b\d+_source>trig b\d+_scf>focus b\d+_density>bdensity
    b\d+_classic>bclassic b\d+_follow>bfollow`),
  filter: table('type>ftype cutoff>cutoff res>res slope>bslope drive>drive dj>djpos sync>sync rate>rate div>lfodiv shape>lfoshape lfo>moddepth stereo>lrphase env>folamt eatt>att erel>rel clip>clip'),
  sat: table('style>satstyle drive>drive punish>punish lowcut>lowcut thump>thump tone>tone highcut>highcut steep>bslope auto>autogain mix>mix out>out hq>quality'),
  patina: table('amount>magnitude noise>noise ntype>gearpick ntone>tilt nfollow>noisefollow nroute>order wobble>wobble wrate>rate flutter>flutter wstereo>lrphase drive>drive dstyle>satstyle (dlow|dhigh)>bandlimit digital>digital srate>srate bits>bits dsmooth>smooth wear>wear tape>gearpick drops>drops dstereo>lrphase wander>drift lowcut>lowcut highcut>highcut tone>tone width>width out>out'),
  forge: table(String.raw`morph.on>partsw (bass.th|drive).follow>followkey sq.b\d.kfreq>scbell wear.warp>wobble wear.sputter>sputter wear.(filters|dither)>smoothdig wear.jitter>digital wear.tmode>speakertone tape.bias>tapebias tape.bump>bump tape.xtalk>xtalk bass.sub>subamt bass.(drive|subdrive)>drive bass.shape>shape bass.squash>glue bass.throat>throat bass.kick>kickroom bass.width>width mix>mix mode>mode in>in out>out os(.render)?>quality
    eco>eco fin.squash>glue fin.clip>clipamt fin.ceiling>ceil fin.match>levelmatch morph>morph bass.xover>xover bass.slope>xslope bass.x\d>xover bass.top>bandlevel bass.b\d.drive>drive bass.b\d.level>bandlevel
    bass.sqtime>mbtime bass.th.(mode|vowel|res)>throat bass.th.hz>cutoff bass.th.fb>fb bass.th.pos>order bass.th.oct>octave bass.k.src>trig bass.k.rate>beatdiv bass.k.rel>rel bass.k.thr>thr
    drive.(shape|b\d.shape)>shape drive.(drive|b\d.drive)>drive drive.tone>tone (drive|sq).bands>bands drive.(feedback|b\d.fb)>fb drive.(dynamics|b\d.dyn)>dynkeep drive.(squash|b\d.squash)>glue
    (drive|sq).x\d>xover (drive|sq).slope>xslope (drive|sq|wear).voice>legacy drive.b\d.(bias|rect)>bias drive.b\d.fbhz>cutoff drive.b\d.(lo|mid|hi)>gain drive.b\d.width>width drive.b\d.pan>pan
    drive.b\d.mix>mix drive.b\d.level>bandlevel (drive|sq).b\d.solo>solo (drive|sq).b\d.mute>mute (drive|sq).b\d.stereo>stereoWhere sq.depth>depth sq.time>mbtime sq.up>up sq.down>down sq.in>in
    sq.char>model sq.out>out sq.phase>phase sq.look>look sq.amount>depth sq.floor>ufloor sq.khp>schp sq.b\d.type>bandmode sq.b\d.thr>thr sq.b\d.uthr>uthr sq.b\d.ratio>ratio sq.b\d.range>range
    sq.b\d.knee>knee sq.b\d.att>att sq.b\d.rel>rel sq.b\d.auto>autorel sq.b\d.key>trig sq.b\d.link>link sq.b\d.gain>bandlevel
    wear.mag>magnitude wear.noise>noise wear.wobble>wobble wear.drive>drive wear.digital>digital wear.wear>wear wear.tone>tone wear.ntype>gearpick wear.ntone>tilt wear.nfollow>noisefollow
    wear.(nroute|order)>order wear.wrate>rate wear.wsync>lfodiv wear.wshape>lfoshape wear.flutter>flutter wear.(wstereo|dstereo)>lrphase wear.dshape>shape wear.d(low|high)>bandlimit wear.srate>srate
    wear.bits>bits wear.smooth>smooth wear.tape>gearpick wear.drops>drops wear.wander>drift wear.lowcut>lowcut wear.highcut>highcut wear.width>width
    tape.input>in tape.(speed|form|cvoice|eq)>gearpick tape.console>charamt tape.wow>wobble tape.hiss>hiss tape.clip>clipamt tape.comp>glue tape.ctype>shape tape.flutter>flutter tape.ceiling>ceil
    ${pre('lfo\\d.', LFO)} ${FOLLOW} ${ENV} (macro\d|xy.[xy])>macro mod\d+.src>msrc mod\d+.dst>mdst mod\d+.amt>mamt`),
  // space
  delay: table('input>in sync>sync beats>time time>time keep>dkeep smooth>glide offset>doffset pan>pan model>dmodel spread>width fb>fb ftype>ftype cutoff>cutoff res>res srate>srate bits>bits dist>distype level>thr knee>knee sym>bias diff>diff dspread>width rate>rate mtime>moddepth mcut>moddepth mix>delaymix tone>tone dry>dry duck>duck'),
  reverb: table('size>rdecay pre>pre lo>lowcut hi>highcut width>width mix>revmix tone>tone space>space duck>duck early>early bass>bassdecay mod>motion'),
  expanse: table(String.raw`rev.curve>swellcurve freeze_mode>freezemode duck_band>focus thick>thick drop_dry>dropdry space.tap_dest>tapsto room.motion>roommove room.spring>spring room.decay_unit>decayunit echo.ratio>righttime echo.feel>feel conv.true>truestereo space.shape>space space.time>time space.spread>width space.density>diff space.fb>fb space.motion>motion duck>duck mix>mix mode>mode room.algo>space room.size>size room.(decay|decay_beats)>rdecay
    room.character>motion (room|echo|rev|conv).tone>tone echo.voice>gearpick echo.time>time echo.fb>fb echo.layout>dmodel echo.wobble>wobble rev.style>g.reverse rev.length>swell rev.space>rdecay rev.gap>pre
    rev.stutter>chance in_lo>lowcut in_hi>highcut (in_lo_slope|in_hi_slope|wet_slope)>bslope drive>drive predelay>pre pre_sync>lfodiv freeze>freeze freeze_fade>glide duck_src>trig duck_att>att duck_rel>rel
    duck_xover>xover duck_curve>beatcurve duck_rate>beatdiv gate>partsw gate_thr>gthr gate_hold>hold gate_rel>e.rel wet_lo>lowcut wet_hi>highcut weq\d.freq>freq weq\d.gain>gain weq\d.ch>stereoWhere weq\d.q>q
    width>width mono>bassmono mono_hz>monohz mix_lock>mixlock quality>quality (throw|throw_mode)>throw at_drop>atdrop song_(drop|key|scale)>songinfo deq\d>damp (space|echo).sync>lfodiv space.mod_rate>rate
    space.bass>bassdecay space.damp>damp space.xover>xover space.tap\d.div>tap space.tap\d.lvl>tap space.shim(_int)?>shimmer space.key>resonate space.pump>duck space.pump_rate>beatdiv room.early>early room.[el]diff>diff
    room.attack>swell room.distance>size room.era>gearpick room.bass>bassdecay room.(bass_x|hi_x)>xover room.gate_hold>hold echo.keep>dkeep echo.glide>glide echo.pitch>transpose echo.sat>drive echo.diff>diff
    echo.lofi>digital echo.age>wear echo.f\d.type>ftype echo.f\d.freq>cutoff echo.f\d.res>res echo.f_route>froute echo.swing>swing echo.accent>accent echo.tap_div>seqrate echo.t\d+.lvl>tap echo.t\d+.pan>pan
    echo.send>throw rev.stutter_div>seqrate ${pre('lfo\\d.', LFO)} ${FOLLOW} ${ENV} (macro\d|xy.[xy])>macro r\d+.src>msrc r\d+.dst>mdst r\d+.amt>mamt
    conv.(ir|file)>irpick conv.size>size conv.decay>rdecay conv.width>width conv.(start|end)>trimpos conv.reverse>g.reverse`),
  bloom: table('route>g.route gmix>grain gsize>grain gdens>grain gsync>lfodiv gspray>g.spray gpitch>transpose gpmode>g.spray gpspray>g.spray grev>g.reverse gpan>width gfb>fb ghold>freeze rmix>resonate rkey>songkey rscale>songkey rvoice>chordset rdecay>rdecay rbright>bright rinharm>inharm smix>shimmer spitch>shimmer samt>transpose sfb>fb sdiff>diff stime>time ssync>lfodiv sdamp>damp density>grain pitch>macro motion>motion space>revmix duck>duck lowcut>lowcut highcut>highcut l(rate|shape|depth|target)>pulse fcut>cutoff fres>res drive>drive'),
  half: table('speed>halfspeed loop>halfloop smooth>smooth (lo|hi)>bandlimit solo>solo mix>mix'),
  warp: table('tns>tension (tslot|vslot)>warpslot trig>warpswitch pos>playpos oneshot>oneshot hold>warphold (tmix|vmix)>mix att>att rel>rel click>warpprotect attack>warpprotect dc>dc len>pumplen keys>midikeys keylo>midikeys'),
  build: table('(crush_highs|pump_band)>highsonly pitch_mode>pitchmove build>build.build mode>mode length>build.length curve>build.curve dir>build.dir gap>build.gap tails>build.tails hit>build.hit headroom>build.headroom (sweep|space|air|roll|pump|crush|width|pitch|motion|glue)>build.part \\w+_in>build.in \\w+_curve>build.pcurve lowcut>lowcut echo>time sduck>duck color>noisetype peak>noiselevel tone>wave tone_lvl>volume rhit>drumsound steps>seqrate fill>fill swing>swing mono_hz>monohz voice>shape tilt>tilt glue_time>mbtime pump_shape>pumpcurve pump_pan>pan pump_place>order motion_type>flangestyle motion_sync>sync (stutter|tape|reverse|fake|dip|wash)>build.extra in_key>songkey keep_lows>bassmono'),
  // movement and width
  chorus: table('mode>model sync>sync rate>rate div>lfodiv depth>moddepth delay>time fb>fb width>width hp>lowcut tone>tone mix>mix'),
  phaser: table('stages>stages sync>sync rate>rate div>lfodiv center>center depth>moddepth fb>fb stereo>lrphase mix>mix'),
  stereo: table('width>width spread>width bass>bassmono bassf>monohz gain>volume pan>pan inv[lr]>invert swap>swap'),
  gyre: table(String.raw`(flange.range|flange.spacing|phase.spacing)>sweeprange phase.colour>tilt trem.law>panlaw shift.monoin>monoin width.method>spreadway (chorus|flange|phase|trem).rate>rate (chorus|flange|phase|trem).depth>moddepth chorus.style>model chorus.(delay|spread)>time chorus.voices>unison chorus.width>width (chorus|shift).tone>tone mix>mix mode>mode
    voice>legacy quality>quality safe>bassmono out>out ${pre('lfo.', LFO)} lfo.retrig>lfomode lfo.smooth>smooth rhythm.steps>seqlen rhythm.s\d>stepval safe_bass>bassmono safe_hz>monohz band>focus band.(lo|hi)>xover
    duck>duck duck.src>trig duck.release>rel (song_key|midi_note)>songinfo (chorus|flange|phase|shift).fb>fb chorus.dim\d>dimension chorus.char>model chorus.detune>detune chorus.focus_..>bandlimit
    flange.style>flangestyle (flange|phase).center>center flange.spread>lrphase (flange|phase).move>movesrc flange.voices>unison (flange|shift).key>songkey flange.octave>octave flange.diffuse>diff phase.stages>stages
    (phase|trem).stereo>lrphase phase.char>model rot.\w+>rotary trem.type>tremtype trem.shape>lfoshape trem.follow>folamt trem.xover>xover shift.(type|amount|dir)>shiftset shift.delay>time shift.lowcut>lowcut
    shift.highcut>highcut shift.sync>sync shift.div>lfodiv shift.carrier>wave shift.octave>octave width.(width|spread|b\d)>width width.bass>bassmono width.bands>bands width.(mid|side)>midside width.pan>pan
    width.x\d>xover width.haas(_ms|_side|_mix)?>haas width.sidecut>lowcut width.pol_[lr]>invert width.swap>swap width.gain>volume`),
  contour: table(String.raw`(volume|filter|pan|width|pitch|time|drive|noise|crush|liquid).follow>lanefollow midi.held>whileheld tension>tension time.tension>tension swing.song>songswing flt.morph>pmorph pattern>patpick lane>lanepick length>pumplen depth>depth smooth>smooth band>focus trigger>trig mix>mix mode>mode (pump|time|filter).voice>legacy swing>swing out>out eco>eco det>focus det.freq>center
    det.thr>thr det.hold>hold det.src>trig midi.oct>octave midi.quant>warpswitch midi.retrig>lfomode midi.vel>vel midi.oneshot>oneshot midi.switch>midikeys xover.(lo|hi)>xover draw.hz>rate squash>glue
    squash.thr>thr squash.ratio>ratio squash.att>att squash.rel>rel \w+.depth>drawlane \w+.len>pumplen \w+.band>focus \w+.smooth>smooth (filter|flt|flt2).type>ftype (filter|flt|flt2).res>res drive.shape>shape drive.max>drive
    pitch.range>bend pitch.snap>songkey noise.type>noisetype noise.level>noiselevel crush.bits>bits crush.rate>srate liquid.type>flangestyle liquid.fb>fb liquid.mix>mix pump.curve>pumpcurve pump.(rate|speed)>beatdiv
    pump.slope>pumpslope pump.(low|high)>pumpband pump.nudge>beatoffset pump.xover>xover pump.pan>pan time.v?slot>warpslot time.length>pumplen time.hold>warphold time.(scratch|inertia)>scratch time.att>att time.rel>rel
    time.[tv]mix>mix time.sync>warpswitch time.pos>playpos time.oneshot>oneshot time.protect>warpprotect (flt|flt2).cutoff>cutoff flt.drive>drive flt.move>moddepth flt.rate>lfodiv flt.hz>rate flt.follow>folamt
    flt.shape>lfoshape flt.stereo>lrphase flt.eatt>att flt.erel>rel flt.esrc>trig flt2.on>partsw flt.route>froute flt.clip>clip gate.steps>seqrate gate.shape>pumpcurve gate.floor>gfloor
    gate.(euclid|rotate|count|density)>euclid gate.stereo>width`),
  // vocal chain
  tune: table('key>tkey scale>tscale retune>retune humanize>humanize flex>flex vibrato>vibrato transpose>transpose formant>formant voice>vtype'),
  voice: table('mode>vstyle pitch>transpose formant>formant link>vlink drive>drive out>out'),
  rider: table('amount>ramount phrase>rphrase up>rup down>rdown speed>rspeed auto>rauto target>rtarget floor>rfloor look>look out>out gate>rfloor'),
  denoise: table('reduction>dnamt sens>sens smooth>smooth learn>dnlearn listen>dnlisten'),
  vocoder: table('engine>vcengine source>vccarrier wave>wave note>vcnote oct>octave bands>vcbands (scale|slope|bw)>vcbandset formant>formant depth>vcdepth tilt>tilt attack>att release>rel det>detect hold>hold enhance>enhance drive>drive unvoiced>unvoiced (uvsens|uvspd)>uvdet hf>hfthrough traces>traces freeze>vfreeze width>width gate>gthr level>vleveler punch>punch mix>mix out>out'),
  lyric: table(String.raw`edit.ref>tref mix>mix mode>mode out>out quality>quality song_(key|scale|chord)>songinfo legacy>legacy tune.key>tkey tune.scale>tscale tune.speed>retune tune.amount>tuneStrength tune.character>tuneCharacter tune.humanize>humanize tune.flex>flex tune.vibrato>vibrato
    (tune|voice|talk).formant>formant tune.flavour>tflavour tune.detect>tdetect tune.input>vtype tune.ref>tref tune.transpose>transpose tune.keep>tkeep tune.chord>tchord tune.(removed|through)>tnoteset tune.notes>tnotes
    tune.fhold>fhold tune.mv.\w+>mkvib edit.tool>edtool edit.tidy>edtidy edit.drift>eddrift edit.wobble>edwobble edit.even>edeven edit.snap>edsnap edit.ab>edab voice.pitch>transpose voice.style>vstyle voice.drive>drive
    voice.harmony>harm voice.spread>harmspread voice.loose>loose voice.link>vlink h\d.(on|type|interval)>hvoice h\d.formant>formant h\d.pan>pan h\d.level>volume h\d.solo>solo harm.attack>e.att harm.release>e.rel
    harm.lowcut>lowcut harm.highcut>highcut harm.gate>gthr harm.width>harmspread harm.latch>latch level.target>rtarget level.amount>ramount level.up>rup level.down>rdown level.speed>rspeed level.music>rmusic level.look>look
    level.auto>rauto level.phrase>rphrase level.(floor|gate)>rfloor (level|clean).sens>sens clean.amount>dnamt clean.hiss>clhiss clean.hum>clhum clean.breaths>clbreath clean.clicks>clclick clean.style>clstyle
    clean.listen>dnlisten clean.learn>dnlearn clean.humbase>clbase clean.n\d>clnoise talk.engine>vcengine talk.carrier>vccarrier talk.bands>vcbands talk.cons>unvoiced talk.width>width talk.release>rel talk.note>vcnote
    talk.oct>octave talk.depth>vcdepth talk.drive>drive talk.step>bitstep talk.nasal>nasal throw.send>throw throw.style>throwstyle throw.duck>duck throw.fb>fb`),
  // meters
  analyzer: table('target>loudtarget slope>anview'),
  lens: table('(lufs|health)>anview target>loudtarget (peak|custom|clublo|clubhi|monodb|sidelow|squash|loudtol|droplu|tonedb|clashdb)>anlimit monohz>monohz eco>eco freeze>anview (section|drop|limited)>songinfo (prism|ribbon|iris|compare|view|fft|bassfft|smooth|slope|avg|avginf|hold|holdinf|fall|main|second|viewlo|viewhi|ksys|levels|phases)>anview'),
  chords: table('detail>chview capo>capo names>capo'),
  keystone: table('detail>chview capo>capo names>capo'),
  // instruments
  vertex: table(String.raw`acid_muffler>muffler acid_filter_fm>filterfm acid_drain>acid osc._m\d>modectl suite\d_engine>slotfx layer_note_feed>layerfeed position>m.position warp>m.warp cutoff>cutoff resonance>res motion>m.motion spread>width dirt>drive space>m.space macro\d+>macro engine>engine voicing>voicing voices>voices (glide|acid_slide)>glide glide_mode>glidemode
    glide_curve>e.curve bend_(up|down)>bend vel_(amt|curve)>vel quality>quality trim>out drift>drift steal>steal filter_route>froute filter_feedback>fb filter_link>flink pan>pan transpose>transpose tune>tune
    (amp|env\d)_delay>e.delay (amp|env\d)_attack>e.att (amp|env\d)_hold>e.hold (amp|env\d)_decay>e.dec (amp|env\d)_sustain>e.sus (amp|env\d)_release>e.rel (amp|env\d)_.curve>e.curve
    lfo\d+_shape>lfoshape lfo\d+_rate>rate lfo\d+_sync>lfodiv lfo\d+_mode>lfomode lfo\d+_phase>lfophase lfo\d+_fade>lfofade (lfo\d+|lane\d|gesture)_smooth>smooth
    (osc.|sub|noise|f\d|bus|gesture)_on>partsw osc._mode>oscmode (osc.|sub|noise)_pan>pan osc._(oct|semi)>transpose sub_oct>octave osc._fine>tune osc._(phase|rand)>startphase osc._unison>unison osc._detune>detune
    osc._width>width osc._blend>ublend osc._umode>umode osc._pos_spread>posspread osc._table>table osc._pos>m.position osc._interp>interp osc._warp\d>warptype osc._warp\d_(amt|mix)>warpamt osc._mod_src>modsrc
    (osc.|sub)_wave>wave osc._pw>pw osc._sync>oscsync osc._drift>drift osc._alg>fmalg osc._fm_fb>fmlevel osc._op\d_ratio>fmratio osc._op\d_level>fmlevel osc._op\d_decay>e.dec (osc.|sub|noise)_route>route
    (osc.|f\d)_keytrack>keytrack osc._level>volume sub_level>sublevel noise_level>noiselevel noise_type>noisetype noise_color>tilt noise_stereo>width f\d_family>ffamily f\d_\w*type>ftype f\d_(amode|model)>ftype
    f\d_slope>bslope f\d_cutoff>cutoff f\d_res>res f\d_drive>drive f\d_mix>mix f\d_pan>pan f\d_gain>gain f\d_scream>scream f\d_[xy]>fmorph f\d_draw\d+>fdraw
    bus_drive>drive bus_dim>dimension bus_(chorus|ctype)>chorus bus_delay>delaymix bus_dtime>time bus_dfb>fb bus_reverb>revmix bus_rsize>rdecay bus_rtone>tone bus_air>air bus_width>width bus_route>g.route
    arp_mode>arp (arp|acid|steps)_rate>seqrate arp_oct>arpoct arp_gate>gate (arp|acid|steps)_swing>swing m\d+_src>msrc m\d+_aux>maux m\d+_dst>mdst m\d+_amt>mamt m\d+_pol>mpol
    acid_voice>acidvoice acid_(accent|threshold)>accent acid_(decay|accent_decay|envmod|sweep)>acid acid_tail>e.rel voice_split>split voice_split_hz>xover note_mode>notemode key_(root|scale)>songkey
    (acid|steps|lane\d)_length>seqlen acid_(transpose|base)>transpose acid_(pattern|chain)>patpick acid_s\d+_(deg|oct|kind)>stepval acid_s\d+_acc>accent acid_s\d+_slide>glide (acid|steps)_s\d+_gate>gate
    (acid_s\d+|steps_s\d+|lane\d)_chance>chance steps_s\d+_(on|semi|vel)>stepval lane\d_rate>seqrate lane\d_v\d+>stepval chord_(type|voicing|lead|in_key|note\d)>chordset strum_\w+>strum gesture_length>seqlen
    gesture_key>midikeys gesture\d_p\d+>gesture bus[ab]_send>send bus[ab]_level>wet bus[ab]_split>splitwhat bus[ab]_split_hz>xover bus[ab]_s\d+_\w+>slotset
    osc._(shape_model|phys_model|spectrum)>model osc._source>samplesrc osc._loop>sloop osc._slices>sliceby osc._(window|dir)>grain clip_slot>patpick mpe\w*>mpe tuning\w*>tuning
    layer_(mode|split|velocity|channel)>layer layer_[ab]_level>volume morph>morph input_gain>in suite\d_mix>mix suite\d_pos>splitwhat`),
  synth: table(String.raw`o\d_wave>wave o\d_shape>pw (o\d|sub|noise)_level>volume o\d_coarse>transpose o\d_fine>tune o\d_pan>pan o\d_warp>warptype o\d_wamt>warpamt (o2_uni|uni_voices)>unison (o2|uni)_detune>detune sub_oct>octave
    noise_color>tilt noise_mode>noisetype uni_width>width uni_blend>ublend an_(drift|var)>drift an_phase>startphase flt_type>ftype flt_model>model flt_cutoff>cutoff flt_res>res flt_drive>drive flt_key>keytrack
    flt_env>mamt flt_hpf>lowcut (amp|mod)_a>e.att (amp|mod)_d>e.dec (amp|mod)_s>e.sus (amp|mod)_r>e.rel l\d_wave>lfoshape l\d_rate>rate l\d_sync>lfodiv l\d_rise>lfofade l\d_mode>lfomode m\d_src>msrc m\d_dst>mdst m\d_amt>mamt
    v_mode>voicing v_glide>glide fx_drive>drive fx_dim>dimension fx_(chorus|cmode)>chorus fx_delay>delaymix fx_dtime>time fx_dfb>fb fx_reverb>revmix fx_rsize>rdecay fx_rtone>tone fx_air>air fx_out>out macro\d>macro
    arp_mode>arp arp_rate>seqrate arp_oct>arpoct arp_gate>gate`),
  chop: table(String.raw`snap>snapswell ramp>rollramp loop_beats>loopbeats perform>performkeys key_fit>keyfit (morph|layer)>layerknob (start|loop_start)>sstart slice_by>sliceby pitch>transpose formant>formant play>playmode roll>roll era>gearpick mode>mode sens>sens (beat_grid|even_n)>sliceby glide>glide pitch_mode>dkeep tune>tune vary>life interp>quality
    gain>volume pan>pan vel_amt>vel attack>e.att hold>e.hold decay>e.dec sustain>e.sus release>e.rel filter>ftype cutoff>cutoff reso>res (fenv|penv)_amt>mamt (fenv|penv)_decay>e.dec lfo_shape>lfoshape lfo_rate>rate lfo_sync>lfodiv
    lfo_(pitch|cut|amp|pan)>mamt mod_type>warptype mod_ratio>fmratio mod_amt>fmlevel trigger>oneshot tone>tone stretch>stretch key_follow>songkey (src_key|song_key|scale)>songkey character>charamt
    (kind|density|spread|pitch_range|formant_range|vel_range)>scatter seed>seed throw(_on)?>throw (avoid|phrase_ends|allow_\w+)>allow rr_mode>life`),
  pulse: table(String.raw`l\d+.chr>drumchar l\d+.age>drumage kick_pitch>kpitch punch>punch tail>tail swing>swing ghosts>ghosts life>life tone>tone drive>drive mode>mode seq>partsw groove\w*>groove sw_\w+>swing song_key>songkey key_snap>songkey ghost_(lvl|tone)>ghosts
    accent>accent aw_\w+>accent fill(_every)?>fill pump>pumpband pump_rel>rel glue>glue shape>shape clip>clipamt trim>out ret_a>revmix room_decay>rdecay room_tone>tone ret_b>delaymix echo_sync>time echo_fb>fb
    bus\d_lvl>volume bus\d_drive>drive perf_rate>roll perf_\w+>perf (pattern|chain)>patpick k.(body|sub|subharm|click|clicktype|clicktone|knock|knockfreq|sample)>kick k.(start|sweep|curve)>ksweep
    k.(decay|subdecay|knockdecay)>tail k.rumble\w*>rumble k.(glide|legato)>glide k.gate>gate k.bassvoice>drumsound k.track_\w+>keytrack l\d+.(voice|var|family|[bc]_voice|[bc]_var)>drumsound l\d+.key>trigkey
    l\d+.(tune|bend|[bcs]_tune)>transpose l\d+.(decay|[bc]_decay)>tail l\d+.(tone|[bc]_tone)>tone l\d+.(level|[bcs]_level)>volume l\d+.pan>pan l\d+.drive>drive l\d+.filter>djpos l\d+.crush>digital l\d+.trans>tattack
    l\d+.(choke|cutby)>choke l\d+.send_a>revmix l\d+.send_b>delaymix l\d+.bus>outbus l\d+.groove>groove l\d+.keytrack>keytrack l\d+.velsens>vel l\d+.glide>glide l\d+.mute>mute l\d+.solo>solo l\d+.s_start>sstart`),
  // the chord and pattern instrument (as an effect, Keystone only names the chords)
  keystoneInst: table(String.raw`mood>ks.mood reshape_on>partsw flip>ks.flip ornament>ks.ornament link>ks.link section>ks.section (key|scale|follow_key|scale_on)>songkey complexity>ks.complexity density>ks.density energy>ks.energy movement>ks.variation feel>ks.time range>ks.range variation>ks.variation page>mode snap>ks.snap
    transpose>transpose harmony>chordset chords_on>chordset (layout|voicing|inversion|lead|passing)>chordset hold>ks.hold (zone_split|bass_hand)>layer gen>ks.gen slot\w*>ks.slot (play_style|bass_style)>ks.style chord_rate>seqrate
    push>ks.time kick_mode>ks.kick slides>glide (staccato|arp_gate)>gate (form|tension|motif)>ks.melody (arp_on|arp_order|arp_retrig)>arp arp_rate>seqrate arp_octaves>arpoct (arp_ratchet|ratchet)>roll strum_\w+>strum
    (groove_on|template)>groove (swing|swing_grid)>swing (push_ms|human_ms)>ks.time human_vel>life speed>seqrate echo\w*>ks.echo chance>chance every>chance vel_(min|max)>ks.velrange (span|limit_\w+)>ks.limit
    seed>seed (teach|audition)>ks.help`),
  grove: table(String.raw`field_[xy]>field tone>tone shape>pw haze>haze swell>swell pump>duck drift>drift mode>mode (amp|e\d)_a>e.att amp_h>e.hold (amp|e\d)_d>e.dec (amp|e\d)_s>e.sus (amp|e\d)_r>e.rel f\d_type>ftype f\d_cut>cutoff
    f\d_res>res f\d_env>mamt f_route>froute lfo\d_shape>lfoshape lfo\d_rate>rate lfo\d_sync>lfodiv lfo\d_retrig>lfomode lfo\d_offset>lfophase st\d_rate>seqrate st\d_glide>glide st\d_\d+>stepval m\d_src>msrc m\d_dst>mdst
    m\d_amt>mamt pump_curve>pumpcurve pump_rate>beatdiv path\w*>field (ai|[a-d])_gsteps>g.spray grain_steps>g.spray song_(key|scale)>songinfo eco>eco out>out ai_engine>vcengine ai_gain>in ai_mix>mix
    (ai|[a-d])_(gsize|gdens|gscan|gdir|gwin)>grain (ai|[a-d])_gspray>g.spray ai_freeze>freeze [a-d]_gfreeze>freeze ai_(key|scale)>songkey ai_voice>chordset (ai|[a-d])_decay>rdecay (ai|[a-d])_bright>bright ai_inharm>inharm
    ai_shimmer>shimmer ai_pulse_\w+>pulse ai_level>leveler [a-d]_(kind|src|exc|mat)>layersrc [a-d]_play>oneshot [a-d]_level>volume [a-d]_pan>pan [a-d]_pitch>transpose [a-d]_fine>tune [a-d]_tone>tone
    [a-d]_keytrack>keytrack [a-d]_vel>vel [a-d]_start>sstart [a-d]_rev>g.reverse [a-d]_loop>sloop [a-d]_route>route [a-d]_wave>wave [a-d]_voices>unison [a-d]_detune>detune [a-d]_gwidth>width`),
};

/** Suite rows that belong to an older effect kept inside a suite device: they mean what they meant there. */
const INNER: Record<string, Record<string, string>> = {
  lyric: { ltune: 'tune', lvoice: 'voice', lrider: 'rider', ldenoise: 'denoise', lvocoder: 'vocoder' },
  grip: { comp: 'comp', fet: 'fet', gate: 'gate', deess: 'deess' },
  forge: { sat: 'sat', mb: 'multiband', pat: 'patina' },
};

const found = new Map<string, TranslationKey | null>();
/** The help text of a control: `kind` is the effect's type or the instrument, `id` the row. */
export function paramHelpKey(kind: string, id: string): TranslationKey | null {
  const at = kind + '/' + id;
  let key = found.get(at);
  if (key === undefined) {
    const dot = id.indexOf('.'), inner = dot > 0 ? INNER[kind]?.[id.slice(0, dot)] : undefined;
    const rules = Object.hasOwn(RULES, inner ?? kind) ? RULES[inner ?? kind] : [];
    const row = inner ? id.slice(dot + 1) : id;
    key = rules.find(r => r.re.test(row))?.key ?? null;
    found.set(at, key);
  }
  return key;
}

/** A control's whole tip: its name, what it is for, then `how` it is operated (either may be missing). */
export function paramTip(kind: string, id: string, label: string, how = ''): string {
  const key = paramHelpKey(kind, id);
  return [key ? (label ? label + '\n' : '') + t(key) : label, how].filter(Boolean).join('\n');
}
