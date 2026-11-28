import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { hasNonLatinScript, transliterateText } from '../transliterate.ts';

describe('transliterate', () => {
  it('fixes Japanese sokuon before digraphs and single kana', () => {
    assert.equal(transliterateText('いっしょ'), 'issho');
    assert.equal(transliterateText('きっしゃ'), 'kissha');
    assert.equal(transliterateText('はっぴょう'), 'happyou');
    assert.equal(transliterateText('まっちょ'), 'matcho');
    assert.equal(transliterateText('きっぷ'), 'kippu');
  });

  it('handles Japanese compounds, repetition marks, and standalone small kana', () => {
    assert.equal(transliterateText('部屋'), 'heya');
    assert.equal(transliterateText('日々'), 'hibi');
    assert.equal(transliterateText('ねぇ'), 'nee');
    assert.equal(transliterateText('イェイ'), 'yei');
  });

  it('handles Cyrillic uppercase П without corrupting Latin P', () => {
    assert.equal(transliterateText('Привет'), 'Privet');
    assert.equal(transliterateText('Привет Peter'), 'Privet Peter');
  });

  it('handles Arabic sheen (ش), ligature لا, and strips harakat', () => {
    assert.equal(transliterateText('شمس'), 'shms');
    assert.equal(transliterateText('لا إله'), 'la ilh');
    assert.equal(transliterateText('شُكْرًا'), 'shkra');
  });

  it('handles Korean Hangul syllables and compatibility jamo', () => {
    assert.equal(transliterateText('사랑해'), 'saranghae');
    assert.equal(transliterateText('ㅋㅋㅋ'), 'kkk');
    assert.equal(hasNonLatinScript('ㅠㅠ'), true);
  });
});
