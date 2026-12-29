import type { ThemeDef } from './theme';

// Actual artifact inscriptions, not generic catchphrases. The second line is the
// little archival detail a producer would find on an imported sleeve or printed insert.
export const EDITION_COPY: Record<ThemeDef['id'],{title:string;detail:string}> = {
  dark:{title:'side a',detail:'33⅓ rpm / long play'},
  light:{title:'unreleased',detail:'dj copy / white label'},
  burnt:{title:'still plays',detail:'scorched sleeve'},
  candy:{title:'peel here',detail:'candy coated / open →'},
  press:{title:'sound in print',detail:'vol. 01 / issue 01'},
  afterdark:{title:'last take',detail:'after midnight'},
  lime:{title:'acid house',detail:'303 / squelch'},
  cobalt:{title:'signal flow',detail:'rev. 01 / patch notes'},
  cherry:{title:'side b',detail:'45 rpm / single'},
  gold:{title:'first master',detail:'no. 001 / 24k'},
};

// Visible color descriptions, not taglines. Swatches are rendered from the actual theme tokens.
export const EDITION_COLORS: Record<ThemeDef['id'],{title:string;detail:string}> = {
  dark:{title:'coal black',detail:'black vinyl / electric pink'},
  light:{title:'paper white',detail:'silver grey / signature pink'},
  burnt:{title:'burnt orange',detail:'espresso / warm cream'},
  candy:{title:'candy pink',detail:'cream / periwinkle'},
  press:{title:'newsprint ivory',detail:'terracotta / sage'},
  afterdark:{title:'midnight violet',detail:'deep indigo / periwinkle'},
  lime:{title:'acid lime',detail:'forest black / chartreuse'},
  cobalt:{title:'cobalt blue',detail:'navy / ice blue'},
  cherry:{title:'cherry red',detail:'blood red / vermilion'},
  gold:{title:'warm gold',detail:'ivory / antique brass'},
};
